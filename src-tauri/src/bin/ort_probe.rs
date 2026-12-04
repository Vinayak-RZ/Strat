fn main() {
    let parakeet = std::env::args().any(|arg| arg == "--parakeet");
    match strat_lib::ort_engine::probe_to_json(parakeet) {
        Ok(json) => println!("{json}"),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}
