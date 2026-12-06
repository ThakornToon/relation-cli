mod analyzer;
mod model;
mod parser;
mod printer;

use std::path::PathBuf;
use clap::{Parser, ValueEnum};

use analyzer::{FunctionRole, ProjectGraph};
use printer::{HierarchyFilter, TerminalPrinter};

#[derive(ValueEnum, Clone, Debug, Default, PartialEq, Eq)]
enum OutputFormat {
    #[default]
    Text,
    Mermaid,
    Json,
}

/// ============================================================================
/// ส่วนกำหนด Flag และ Argument (CLI Schema)
/// ============================================================================
/// Clap จะใช้ Struct นี้เป็น "แม่แบบ" ในการแกะข้อความที่ผู้ใช้พิมพ์ใน Terminal
///
/// ตัวอย่างการพิมพ์ใน Terminal และค่าที่จะถูกแปลงมาใส่ตัวแปร:
/// 1. `relation`                  ➜ path = ".", symbol = None, levels = false
/// 2. `relation ./src`            ➜ path = "./src", symbol = None, levels = false
/// 3. `relation -s log_info`      ➜ path = ".", symbol = Some("log_info")
/// 4. `relation -l`               ➜ path = ".", levels = true
/// 5. `relation ./src -v`         ➜ path = "./src", show_vars = true
#[derive(Parser, Debug)]
#[command(
    name = "relation",
    author = "ThakornToon",
    version = "0.1.0",
    about = "🔍 เครื่องมือช่วยวิเคราะห์ความสัมพันธ์ของฟังก์ชันและตัวแปรใน Terminal (Rust / Java / C++ / C)"
)]
struct Cli {
    /// เส้นทางของไฟล์หรือโฟลเดอร์ที่ต้องการตรวจสอบ (เช่น ./src หรือ main.rs)
    /// ตัวอย่าง: `relation ./src` หรือถ้าไม่ใส่จะใช้ "." (โฟลเดอร์ปัจจุบัน)
    #[arg(default_value = ".")]
    path: PathBuf,

    /// ระบุชื่อ Symbol เพื่อดูความสัมพันธ์เจาะลึก (ใครเรียกมัน / มันเรียกใคร)
    /// ตัวอย่าง: `relation -s log_info` หรือ `relation --symbol log_info`
    #[arg(short, long)]
    symbol: Option<String>,

    /// จัดระดับความลึกของฟังก์ชัน (Hierarchy Levels) เพื่อบอกลำดับที่ควรเริ่มอ่านโค้ด
    /// ตัวอย่าง: `relation -l` หรือ `relation --levels`
    #[arg(short = 'l', long)]
    levels: bool,

    /// แสดงตัวแปรในภาพรวมด้วย (ปกติจะแสดงเฉพาะ Function เพื่อความกระชับ)
    /// ตัวอย่าง: `relation -v` หรือ `relation --show-vars`
    #[arg(short = 'v', long)]
    show_vars: bool,

    /// ซ่อนการเรียกฟังก์ชันภายนอกที่ไม่ได้สร้างเองในโปรเจกต์ (external / stdlib / unresolved)
    /// ตัวอย่าง: `relation -i` หรือ `relation -s main -i`
    #[arg(short = 'i', long, visible_alias = "no-external")]
    internal_only: bool,

    /// แสดงรายการ called by / calls ทั้งหมดโดยไม่ย่อ (+N more)
    #[arg(long)]
    verbose: bool,

    /// แสดงผลแบบกระชับในโหมด -l (ซ่อนรายละเอียด called by / calls)
    #[arg(short = 'c', long)]
    compact: bool,

    /// แสดงสายการเรียกต่อเนื่องแบบ Tree สำหรับโหมด -s
    #[arg(short = 't', long)]
    tree: bool,

    /// ความลึกสูงสุดของ Call Tree ในโหมด -s --tree
    #[arg(short = 'd', long, default_value_t = 4)]
    depth: usize,

    /// กรองเฉพาะฟังก์ชันระดับ Critical (🔴) ในโหมด -l
    #[arg(long)]
    critical: bool,

    /// กรองเฉพาะฟังก์ชันที่มีการเรียกวน (🔄 Cyclic) ในโหมด -l
    #[arg(long)]
    cyclic: bool,

    /// กรองตามบทบาทในโหมด -l (คั่นด้วยจุลภาค เช่น hub,dispatcher,utility)
    #[arg(long)]
    role: Option<String>,

    /// รูปแบบผลลัพธ์ (text, mermaid, json)
    #[arg(short = 'f', long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// ข้ามโฟลเดอร์หรือไฟล์ที่ตรงกับแพทเทิร์น (ระบุซ้ำหรือคั่นด้วยจุลภาคได้ เช่น --exclude tests,fixtures)
    #[arg(long = "exclude", value_name = "PATTERN")]
    exclude: Vec<String>,
}

fn main() {
    // -------------------------------------------------------------------------
    // ขั้นตอนที่ 1: ดึงข้อความจาก Terminal มาแกะใส่ตัวแปร `args`
    // (ถ้าผู้ใช้พิมพ์ flag ผิด หรือพิมพ์ --help ตัว parse() จะจัดการและจบโปรแกรมให้ทันที)
    // -------------------------------------------------------------------------
    let args = Cli::parse();

    let target_path = args.path;
    if !target_path.exists() {
        eprintln!("❌ ไม่พบไฟล์หรือโฟลเดอร์: {}", target_path.display());
        std::process::exit(1);
    }

    // -------------------------------------------------------------------------
    // ขั้นตอนที่ 2: สแกนไฟล์ทั้งหมดและสร้างกราฟความสัมพันธ์ (Relation Graph)
    // -------------------------------------------------------------------------
    let excludes: Vec<String> = args
        .exclude
        .iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let graph = match ProjectGraph::scan_with_excludes(&target_path, &excludes) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("❌ เกิดข้อผิดพลาดในการวิเคราะห์: {e}");
            std::process::exit(1);
        }
    };

    // แปลง --role และสร้าง Filter สำหรับใช้ร่วมกันทั้งโหมด text (-l), mermaid และ json
    let mut roles = Vec::new();
    if let Some(ref role_arg) = args.role {
        for raw in role_arg.split(',') {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            match FunctionRole::from_str_name(trimmed) {
                Some(r) => roles.push(r),
                None => {
                    eprintln!(
                        "❌ ไม่รู้จัก role '{trimmed}' (ค่าที่ใช้ได้: entry, hub, dispatcher, utility, bridge, leaf, isolated)"
                    );
                    std::process::exit(1);
                }
            }
        }
    }
    let filter = HierarchyFilter {
        critical_only: args.critical,
        cyclic_only: args.cyclic,
        roles,
    };

    // -------------------------------------------------------------------------
    // ขั้นตอนที่ 3: Router - ตรวจสอบว่าผู้ใช้สั่งเปิด Flag ไหนมา แล้วรันฟังก์ชันนั้น
    // -------------------------------------------------------------------------
    let export_depth = if args.tree { args.depth } else { 1 };
    match args.format {
        OutputFormat::Mermaid => {
            TerminalPrinter::print_mermaid(&graph, &filter, args.symbol.as_deref(), export_depth);
            return;
        }
        OutputFormat::Json => {
            TerminalPrinter::print_json(&graph, &filter, args.symbol.as_deref(), export_depth);
            return;
        }
        OutputFormat::Text => {}
    }

    if args.levels {
        // 🚀 กรณีที่ 1: ผู้ใช้พิมพ์ flag `-l` หรือ `--levels`
        TerminalPrinter::print_hierarchy_levels(&graph, args.compact, args.verbose, &filter);

    } else if let Some(ref sym) = args.symbol {
        // 🎯 กรณีที่ 2: ผู้ใช้พิมพ์ flag `-s <ชื่อ>` หรือ `--symbol <ชื่อ>`
        if args.tree {
            TerminalPrinter::print_symbol_tree(&graph, sym, args.depth, args.internal_only);
        } else {
            TerminalPrinter::print_symbol_detail(&graph, sym, args.internal_only);
        }

    } else {
        // 📂 กรณีที่ 3: โหมดปกติ Default
        TerminalPrinter::print_overview(&graph, &target_path, args.show_vars, args.internal_only, args.verbose);
    }
}
