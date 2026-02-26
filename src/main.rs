use clap::Parser;
use log::info;
use rust_htslib::bam::record::Record;
use rust_htslib::bam::{self, Read as HtslibRead};
use std::path::PathBuf;
use std::time::Instant;

/// A high-performance SAM/BAM/CRAM duplicate marker using a Bloom filter.
/// Reads from standard input and writes CRAM to standard output.
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Expected number of unique reads to process. This sizes the bloom filter.
    #[arg(short, long, default_value_t = 100_000_000)]
    expected_items: usize,

    /// Acceptable false positive rate for the bloom filter.
    #[arg(short, long, default_value_t = 0.0001)]
    false_pos_rate: f64,

    /// Optional reference FASTA for CRAM compression.
    #[arg(short, long)]
    reference: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let args = Args::parse();

    info!(
        "Initializing Bloom filter for {} expected items with FPR: {}",
        args.expected_items, args.false_pos_rate
    );

    // Initialize the Bloom Filter.
    // Given the parameters, this will allocate a highly memory-efficient bit array.
    let start_init = Instant::now();
    let mut bloom_filter = fastbloom::BloomFilter::with_false_pos(args.false_pos_rate)
        .expected_items(args.expected_items);
    info!("Bloom filter initialized in {:?}", start_init.elapsed());

    // Stream SAM/BAM/CRAM from standard input
    let mut reader = bam::Reader::from_stdin()?;
    let header = bam::Header::from_template(reader.header());

    // Setup writer to standard output. Format is determined by the `writer` configuration, but
    // `bam::Writer::from_stdout` defaults to BAM, so we must explicitly use CRAM if needed,
    // though htslib's `rust-htslib` might require a path for CRAM.
    // Instead, we can build a writer writing to stdout with CRAM format.
    let out_path = std::env::var("OUT_CRAM").unwrap_or_else(|_| "-".to_string());

    let mut writer = if let Some(ref_path) = &args.reference {
        let mut w = bam::Writer::from_path(&out_path, &header, bam::Format::Cram)?;
        // HTSlib requires setting the reference for CRAMs to achieve max compression
        w.set_reference(ref_path)?;
        w
    } else {
        // Unreferenced CRAM (bigger file size, but still standard)
        bam::Writer::from_path(&out_path, &header, bam::Format::Cram)?
    };

    let mut record = Record::new();
    let mut total_reads = 0u64;
    let mut duplicate_reads = 0u64;

    let start_processing = Instant::now();

    // Iterate over the input stream
    while let Some(r) = reader.read(&mut record) {
        r?; // Check for IO/format errors
        total_reads += 1;

        if total_reads % 1_000_000 == 0 {
            info!("Processed {} reads...", total_reads);
        }

        // For this example tool, we define a "duplicate" strictly by the read's DNA sequence.
        // In a real-world scenario (like Picard MarkDuplicates), you would hash a combination of:
        // `Reference ID` + `Mapping Position` + `Strand` + `Read Group`.
        // Hashing the raw sequence is extremely fast and effective for optical/PCR deduplication
        // in unmapped or single-end reads.
        let seq = record.seq().as_bytes();

        if bloom_filter.contains(&seq) {
            // It's a duplicate! Mark the SAM Flag.
            // 0x0400 is the standard SAM flag for PCR or optical duplicate.
            let mut flags = record.flags();
            flags |= 1024; // 0x400
            record.set_flags(flags);
            duplicate_reads += 1;
        } else {
            // Unseen read. Add its sequence to the Bloom filter.
            bloom_filter.insert(&seq);
        }

        // Write the (potentially modified) record out to the CRAM stream
        writer.write(&record)?;
    }

    info!("Processing complete in {:?}", start_processing.elapsed());
    info!("Total reads evaluated: {}", total_reads);
    info!(
        "Duplicate reads marked: {} ({:.2}%)",
        duplicate_reads,
        (duplicate_reads as f64 / total_reads as f64) * 100.0
    );

    Ok(())
}
