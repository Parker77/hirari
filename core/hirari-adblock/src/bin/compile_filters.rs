//! CLI helper invoked by `scripts/build_filters.py` to compile raw filter lists into `hirari_filters.dat`.

use std::env;
use std::fs;
use std::path::PathBuf;

use adblock::Engine;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("Usage: compile_filters <input_rules.txt> <output_filters.dat>");
        std::process::exit(2);
    }

    let input_path = PathBuf::from(&args[1]);
    let output_path = PathBuf::from(&args[2]);

    let raw = fs::read_to_string(&input_path)?;
    let engine = Engine::new_with_list_text(raw);
    let serialized = engine.serialize();

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output_path, serialized)?;
    Ok(())
}
