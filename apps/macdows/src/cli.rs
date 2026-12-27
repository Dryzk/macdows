use std::{env, process::ExitCode};

pub fn run() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = "Usage: macdows map-edge <offset> <source-length> <target-length>";
    match args.as_slice() {
        [] => {
            println!(
                "Macdows {} ({}/{})",
                env!("CARGO_PKG_VERSION"),
                env::consts::OS,
                env::consts::ARCH
            );
            println!("{usage}");
            ExitCode::SUCCESS
        }
        [command, offset, source, target] if command == "map-edge" => {
            let mapped = || {
                macdows_core::map_edge_offset(
                    offset.parse().ok()?,
                    source.parse().ok()?,
                    target.parse().ok()?,
                )
            };
            match mapped() {
                Some(value) => {
                    println!("{value}");
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!(
                        "Use positive edge lengths and an offset from 0 to source-length minus 1."
                    );
                    ExitCode::from(2)
                }
            }
        }
        _ => {
            eprintln!("{usage}");
            ExitCode::from(2)
        }
    }
}
