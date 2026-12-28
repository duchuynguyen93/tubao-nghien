//! `cargo run -p tubao-nghien-app --example sample -- OUT.xlsx`: writes the ledger the window
//! test opens, for trying a built app out on any system.

#[allow(dead_code)]
#[path = "../tests/fixture.rs"]
mod fixture;

fn main() -> std::io::Result<()> {
    let Some(out) = std::env::args_os().nth(1) else {
        eprintln!("sample OUT.xlsx");
        std::process::exit(2);
    };
    let dir = tempfile::tempdir()?;
    std::fs::copy(fixture::ledger(dir.path()), out)?;
    Ok(())
}
