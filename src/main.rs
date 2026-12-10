use sakura_nene::config::Config;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let config = Config::ler(&std::fs::read_to_string("config.toml")?)?;
    println!("{} áreas configuradas", config.areas.len());
    Ok(())
}
