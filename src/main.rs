use rust_optimization_anything::baseline::{
    capture_baseline, init_project, load_config, run_gate,
};
use rust_optimization_anything::i18n::Lang;
use rust_optimization_anything::json::JsonValue;
use rust_optimization_anything::mcp::run_stdio_server;
use rust_optimization_anything::portability::{
    format_portability_human_lang, format_portability_markdown, portability_to_json,
    scan_portability,
};
use rust_optimization_anything::runner::run_doctor;
use rust_optimization_anything::scanner::{scan_project, FormatOptions, Severity};
use rust_optimization_anything::snapshot::{create_snapshot, list_snapshots, rollback_snapshot};
use std::env;
use std::fs;
use std::path::Path;
use std::process;

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if let Err(err) = dispatch(&raw_args) {
        eprintln!("error: {}", err);
        process::exit(1);
    }
}

fn extract_lang(raw_args: &[String]) -> Result<(Lang, Vec<String>), String> {
    let mut lang = Lang::from_env();
    let mut rest = Vec::with_capacity(raw_args.len());
    let mut i = 0;
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if arg == "--lang" {
            i += 1;
            let val = raw_args
                .get(i)
                .ok_or_else(|| "Missing value for --lang (expected en or tr)".to_string())?;
            lang = Lang::parse(val)?;
        } else if let Some(val) = arg.strip_prefix("--lang=") {
            lang = Lang::parse(val)?;
        } else {
            rest.push(arg.clone());
        }
        i += 1;
    }
    Ok((lang, rest))
}

fn dispatch(raw_args: &[String]) -> Result<(), String> {
    let (lang, args) = extract_lang(raw_args)?;
    let Some(cmd) = args.first() else {
        print_help(lang);
        return Ok(());
    };

    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            print_help(lang);
            Ok(())
        }
        "-V" | "--version" | "version" => {
            println!("roa {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "scan" => cmd_scan(&args[1..], lang),
        "portability" => cmd_portability(&args[1..], lang),
        "baseline" => cmd_baseline(&args[1..], lang),
        "gate" => cmd_gate(&args[1..], lang),
        "snapshot" => cmd_snapshot(&args[1..], lang),
        "rollback" => cmd_rollback(&args[1..], lang),
        "doctor" => cmd_doctor(&args[1..], lang),
        "init" => cmd_init(&args[1..]),
        "mcp" => run_stdio_server(),
        other => Err(format!(
            "Unknown command '{}'. Run `roa --help` for usage.",
            other
        )),
    }
}

fn cmd_scan(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut format = "text".to_string();
    let mut opts = FormatOptions::default();
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            "--top" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --top".to_string())?;
                let n = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for --top: '{}'", raw))?;
                opts.top = Some(n);
            }
            "--all" => {
                opts.top = None;
            }
            "--min-severity" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --min-severity".to_string())?;
                opts.min_severity = Some(Severity::parse(raw)?);
            }
            "--out" => {
                i += 1;
                out_path = Some(
                    args.get(i)
                        .ok_or_else(|| "Missing value for --out".to_string())?
                        .to_string(),
                );
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `scan`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    let report = scan_project(Path::new(&path))?;

    if let Some(ref dest) = out_path {
        let md = report.format_markdown();
        fs::write(dest, md)
            .map_err(|e| format!("Failed to write report '{}': {}", dest, e))?;
        println!(
            "Saved Markdown report to {} ({} total: {} high, {} medium, {} low across {} files)",
            dest,
            report.summary.total,
            report.summary.high,
            report.summary.medium,
            report.summary.low,
            report.files_scanned
        );
        return Ok(());
    }

    match format.as_str() {
        "json" => {
            if opts.min_severity.is_some() || opts.top != Some(25) {
                let filtered = report.filtered(&opts);
                println!("{}", filtered.to_json().to_pretty_string());
            } else {
                println!("{}", report.to_json().to_pretty_string());
            }
        }
        "markdown" | "md" => print!("{}", report.format_markdown()),
        "text" => print!("{}", report.format_human_with_options_lang(&opts, lang)),
        other => {
            return Err(format!(
                "Unknown format '{}' (expected text, json, or markdown)",
                other
            ));
        }
    }
    Ok(())
}

fn cmd_portability(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut format = "text".to_string();
    let mut opts = FormatOptions::default();
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            "--top" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --top".to_string())?;
                let n = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for --top: '{}'", raw))?;
                opts.top = Some(n);
            }
            "--all" => {
                opts.top = None;
            }
            "--min-severity" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --min-severity".to_string())?;
                opts.min_severity = Some(Severity::parse(raw)?);
            }
            "--out" => {
                i += 1;
                out_path = Some(
                    args.get(i)
                        .ok_or_else(|| "Missing value for --out".to_string())?
                        .to_string(),
                );
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `portability`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    let report = scan_portability(Path::new(&path))?;

    if let Some(ref dest) = out_path {
        let md = format_portability_markdown(&report);
        fs::write(dest, md)
            .map_err(|e| format!("Failed to write report '{}': {}", dest, e))?;
        println!(
            "Saved portability Markdown report to {} ({} total: {} high, {} medium, {} low across {} files)",
            dest,
            report.summary.total,
            report.summary.high,
            report.summary.medium,
            report.summary.low,
            report.files_scanned
        );
        return Ok(());
    }

    match format.as_str() {
        "json" => {
            if opts.min_severity.is_some() || opts.top != Some(25) {
                let filtered = report.filtered(&opts);
                println!("{}", portability_to_json(&filtered).to_pretty_string());
            } else {
                println!("{}", portability_to_json(&report).to_pretty_string());
            }
        }
        "markdown" | "md" => print!("{}", format_portability_markdown(&report)),
        "text" => print!("{}", format_portability_human_lang(&report, &opts, lang)),
        other => {
            return Err(format!(
                "Unknown format '{}' (expected text, json, or markdown)",
                other
            ));
        }
    }
    Ok(())
}

fn cmd_baseline(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut format = "text".to_string();
    let mut bench_cmd: Option<String> = None;
    let mut runs: Option<usize> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            "--bench-cmd" => {
                i += 1;
                bench_cmd = Some(
                    args.get(i)
                        .ok_or_else(|| "Missing value for --bench-cmd".to_string())?
                        .to_string(),
                );
            }
            "--runs" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --runs".to_string())?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for --runs: '{}'", raw))?;
                if parsed == 0 {
                    return Err("Invalid integer for --runs: '0' (expected >= 1)".to_string());
                }
                runs = Some(parsed);
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `baseline`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    let project_path = Path::new(&path);
    let cfg = load_config(project_path)?;
    let effective_bench_cmd = bench_cmd.or(cfg.bench_cmd);
    let effective_runs = runs.unwrap_or(cfg.bench_runs);

    let base = capture_baseline(project_path, effective_bench_cmd.as_deref(), effective_runs)?;
    match format.as_str() {
        "json" => println!("{}", base.to_json().to_pretty_string()),
        "text" => print!("{}", base.format_human_lang(lang)),
        other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
    }
    Ok(())
}

fn cmd_gate(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut format = "text".to_string();
    let mut max_regression_pct: Option<f64> = None;
    let mut clippy_override: Option<bool> = None;
    let mut auto_rollback_override: Option<bool> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            "--max-regression-pct" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --max-regression-pct".to_string())?;
                let parsed = raw
                    .parse::<f64>()
                    .map_err(|_| format!("Invalid number for --max-regression-pct: '{}'", raw))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    return Err(format!(
                        "Invalid number for --max-regression-pct: '{}' (expected finite number >= 0)",
                        raw
                    ));
                }
                max_regression_pct = Some(parsed);
            }
            "--no-clippy" => {
                clippy_override = Some(false);
            }
            "--clippy" => {
                clippy_override = Some(true);
            }
            "--auto-rollback" => {
                auto_rollback_override = Some(true);
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `gate`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    let project_path = Path::new(&path);
    let cfg = load_config(project_path)?;
    let effective_max_regression_pct = max_regression_pct.unwrap_or(cfg.max_regression_pct);
    let effective_run_clippy = clippy_override.unwrap_or(cfg.run_clippy_on_gate);
    let effective_auto_rollback = auto_rollback_override.unwrap_or(cfg.auto_rollback);

    let report = run_gate(
        project_path,
        effective_max_regression_pct,
        effective_run_clippy,
        effective_auto_rollback,
    )?;
    match format.as_str() {
        "json" => println!("{}", report.to_json().to_pretty_string()),
        "text" => print!("{}", report.format_human_lang(lang)),
        other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
    }
    if !report.passed {
        process::exit(2);
    }
    Ok(())
}

fn cmd_snapshot(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut label = "manual".to_string();
    let mut format = "text".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--label" => {
                i += 1;
                label = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --label".to_string())?
                    .to_string();
            }
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `snapshot`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    let info = create_snapshot(Path::new(&path), &label)?;
    match format.as_str() {
        "json" => println!("{}", info.to_json().to_pretty_string()),
        "text" => print!("{}", info.format_human_lang(lang)),
        other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
    }
    Ok(())
}

fn cmd_rollback(args: &[String], lang: Lang) -> Result<(), String> {
    let mut path = ".".to_string();
    let mut snapshot_id: Option<String> = None;
    let mut list_only = false;
    let mut format = "text".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                i += 1;
                snapshot_id = Some(
                    args.get(i)
                        .ok_or_else(|| "Missing value for --id".to_string())?
                        .to_string(),
                );
            }
            "--list" => {
                list_only = true;
            }
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `rollback`", flag));
            }
            positional => {
                path = positional.to_string();
            }
        }
        i += 1;
    }

    if list_only {
        let list = list_snapshots(Path::new(&path))?;
        match format.as_str() {
            "json" => {
                let arr = JsonValue::Array(list.iter().map(|s| s.to_json()).collect());
                println!("{}", arr.to_pretty_string());
            }
            "text" => {
                if list.is_empty() {
                    println!("No snapshots found.");
                } else {
                    for s in list {
                        println!("{}  (label: {}, {} files)", s.id, s.label, s.file_count);
                    }
                }
            }
            other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
        }
        return Ok(());
    }

    let report = rollback_snapshot(Path::new(&path), snapshot_id.as_deref())?;
    match format.as_str() {
        "json" => println!("{}", report.to_json().to_pretty_string()),
        "text" => print!("{}", report.format_human_lang(lang)),
        other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
    }
    Ok(())
}

fn cmd_doctor(args: &[String], lang: Lang) -> Result<(), String> {
    let mut format = "text".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                format = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --format".to_string())?
                    .to_string();
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown flag '{}' for `doctor`", flag));
            }
            other => {
                return Err(format!("Unexpected argument '{}' for `doctor`", other));
            }
        }
        i += 1;
    }

    let report = run_doctor();
    match format.as_str() {
        "json" => println!("{}", report.to_json().to_pretty_string()),
        "text" => print!("{}", report.format_human_lang(lang)),
        other => return Err(format!("Unknown format '{}' (expected text or json)", other)),
    }
    Ok(())
}

fn cmd_init(args: &[String]) -> Result<(), String> {
    let path = args.first().map(|s| s.as_str()).unwrap_or(".");
    let cfg = init_project(Path::new(path))?;
    println!("Initialized roa config at {}", cfg.display());
    Ok(())
}

fn print_help(lang: Lang) {
    match lang {
        Lang::Tr => println!(
            "\
rust-optimization-anything (roa) v{} — Osman ARIK (MIT)
Coklu platform, sifir bagimlilikli Rust optimizasyon, uyumluluk, yedekleme ve MCP araci.

KULLANIM:
  roa [--lang tr|en] <KOMUT> [SECENEKLER]

KOMUTLAR:
  scan [yol] [--top N | --all] [--min-severity high|medium|low] [--out roa-rapor.md] [--format text|json|markdown]
      Rust kaynak kodlarini ve Cargo.toml release profilini optimizasyon firsatlari icin tarar.

  portability [yol] [--top N | --all] [--min-severity high|medium|low] [--out portability-report.md] [--format text|json|markdown]
      Windows/Linux/macOS uyumluluk engellerini (OS API, shell, dosya yolu, OpenSSL vb.) tespit eder.

  baseline [yol] [--bench-cmd \"<komut>\"] [--runs N] [--format text|json]
      Testleri calistirir, release derler, boyut/hiz olcer ve otomatik yedek alir (.roa/baseline.json).

  gate [yol] [--max-regression-pct F] [--no-clippy] [--auto-rollback] [--format text|json]
      Optimizasyonlari .roa/baseline.json ile karsilastirir; hata olursa --auto-rollback ile geri alir.

  snapshot [yol] [--label <ad>] [--format text|json]
      Cargo.toml, Cargo.lock ve .rs dosyalarini .roa/snapshots/ altina yedekler.

  rollback [yol] [--id <snapshot_id>] [--list] [--format text|json]
      Secilen veya en son yedege geri doner (once pre-rollback guvenlik yedegi alir).

  doctor [--format text|json]
      OS, mimari, cargo, rustc, clippy, linker ve git durumunu kontrol eder.

  init [yol]
      Projede .roa/config.json olusturur.

  mcp
      stdin/stdout uzerinden JSON-RPC 2.0 MCP sunucusunu baslatir.

  --lang tr|en     Cikti dilini sec (veya ROA_LANG=tr ortam degiskeni).
  --help, -h       Yardim mesajini goster.
  --version, -V    Surum bilgisini goster.",
            env!("CARGO_PKG_VERSION")
        ),
        Lang::En => println!(
            "\
rust-optimization-anything (roa) v{} — Osman ARIK (MIT)
Cross-platform, zero-dependency Rust optimization scanner, portability checker, gate, rollback, and MCP server.

USAGE:
  roa [--lang en|tr] <COMMAND> [OPTIONS]

COMMANDS:
  scan [path] [--top N | --all] [--min-severity high|medium|low] [--out report.md] [--format text|json|markdown]
      Scan Rust sources and Cargo.toml release profiles for optimization opportunities.

  portability [path] [--top N | --all] [--min-severity high|medium|low] [--out portability-report.md] [--format text|json|markdown]
      Detect Windows/Linux/macOS portability blockers (unguarded OS APIs, shells, paths, deps, OpenSSL).

  baseline [path] [--bench-cmd \"<cmd>\"] [--runs N] [--format text|json]
      Run tests, build --release, record binary sizes, optionally benchmark, and save .roa/baseline.json.

  gate [path] [--max-regression-pct F] [--no-clippy] [--auto-rollback] [--format text|json]
      Verify optimizations against .roa/baseline.json (tests, clippy, release build, size, latency, scan).

  snapshot [path] [--label <name>] [--format text|json]
      Save a backup snapshot of Cargo.toml, Cargo.lock, and all .rs files under .roa/snapshots/.

  rollback [path] [--id <snapshot_id>] [--list] [--format text|json]
      Restore files from a snapshot (saves a pre-rollback safety snapshot first).

  doctor [--format text|json]
      Check OS, arch, cargo, rustc, clippy, linkers, and git availability.

  init [path]
      Initialize .roa/config.json in a Rust project.

  mcp
      Start the JSON-RPC 2.0 MCP server on stdin/stdout.

  --lang en|tr     Output language (or set ROA_LANG=tr).
  --help, -h       Show this help message.
  --version, -V    Show version information.",
            env!("CARGO_PKG_VERSION")
        ),
    }
}
