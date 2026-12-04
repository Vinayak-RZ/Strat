fn main() {
    let minutes = std::env::var("STRAT_ENDURANCE_MINUTES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(60);
    if let Err(err) = strat_lib::endurance::run(minutes) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
