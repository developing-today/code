fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = id_flock_comparison::compare()?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
