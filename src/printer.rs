use std::collections::BTreeMap;
use std::path::Path;
use colored::Colorize;

use crate::analyzer::{CallerInfo, CouplingHeat, FunctionRole, FunctionTierInfo, ProjectGraph};
use crate::model::SymbolKind;

const MAX_INLINE_ITEMS: usize = 4;

#[derive(Debug, Default)]
pub struct HierarchyFilter {
    pub critical_only: bool,
    pub cyclic_only: bool,
    pub roles: Vec<FunctionRole>,
}

impl HierarchyFilter {
    pub fn is_active(&self) -> bool {
        self.critical_only || self.cyclic_only || !self.roles.is_empty()
    }

    pub fn matches(&self, item: &FunctionTierInfo) -> bool {
        if self.critical_only && item.heat != CouplingHeat::Critical {
            return false;
        }
        if self.cyclic_only && !item.is_cyclic {
            return false;
        }
        if !self.roles.is_empty() && !self.roles.contains(&item.role) {
            return false;
        }
        true
    }
}

pub struct TerminalPrinter;

impl TerminalPrinter {
    fn format_callers(callers: &[CallerInfo], verbose: bool) -> String {
        let limit = if verbose { callers.len() } else { MAX_INLINE_ITEMS };
        let mut parts: Vec<String> = callers
            .iter()
            .take(limit)
            .map(|c| {
                let fname = c.file.file_name().unwrap_or_default().to_string_lossy();
                format!("{} ({}:{})", c.caller_name.cyan(), fname.dimmed(), c.line.to_string().yellow())
            })
            .collect();
        if callers.len() > limit {
            parts.push(format!("(+{} more)", callers.len() - limit).dimmed().to_string());
        }
        parts.join(", ")
    }

    fn format_callees_inline(callees: &[String], verbose: bool) -> String {
        let limit = if verbose { callees.len() } else { MAX_INLINE_ITEMS };
        let mut parts: Vec<String> = callees
            .iter()
            .take(limit)
            .map(|c| c.bright_cyan().to_string())
            .collect();
        if callees.len() > limit {
            parts.push(format!("(+{} more)", callees.len() - limit).dimmed().to_string());
        }
        parts.join(", ")
    }

    /// แสดงภาพรวมของโปรเจกต์ เรียงตามไฟล์และฟังก์ชัน
    pub fn print_overview(
        graph: &ProjectGraph,
        target_path: &Path,
        show_vars: bool,
        internal_only: bool,
        verbose: bool,
    ) {
        println!();
        println!(
            "{}",
            "╔══════════════════════════════════════════════════════════╗"
                .bright_blue()
        );
        println!(
            "{}  {}",
            "║".bright_blue(),
            format!("🔍 Code Relation Overview for: {}", target_path.display())
                .bold()
                .white()
        );
        println!(
            "{}",
            "╚══════════════════════════════════════════════════════════╝"
                .bright_blue()
        );
        println!();

        if graph.files.is_empty() {
            println!("{}", "  ⚠️ ไม่พบไฟล์ที่รองรับ (.rs, .java, .cpp, .c, .h, .hpp) ในเส้นทางนี้".yellow());
            return;
        }

        // จัดกลุ่มตามไฟล์
        let mut files_map: BTreeMap<String, Vec<&crate::model::SymbolDef>> = BTreeMap::new();
        for def in graph.get_all_definitions() {
            if !show_vars && def.kind == SymbolKind::Variable {
                continue;
            }
            files_map
                .entry(def.file.to_string_lossy().to_string())
                .or_default()
                .push(def);
        }

        for (file_path, defs) in files_map {
            println!("📂 {}", file_path.bold().bright_green());

            for (idx, def) in defs.iter().enumerate() {
                let is_last_def = idx == defs.len() - 1;
                let branch = if is_last_def { "└──" } else { "├──" };
                let child_indent = if is_last_def { "    " } else { "│   " };

                let kind_badge = match def.kind {
                    SymbolKind::Function => format!("[{}]", def.kind.badge()).cyan(),
                    SymbolKind::Method => format!("[{}]", def.kind.badge()).blue(),
                    SymbolKind::Variable => format!("[{}]", def.kind.badge()).yellow(),
                };

                let scope_prefix = def
                    .scope
                    .as_ref()
                    .map(|s| format!("{}.", s.dimmed()))
                    .unwrap_or_default();

                println!(
                    "  {} {} {}{} {}",
                    branch.dimmed(),
                    kind_badge,
                    scope_prefix,
                    def.name.bold(),
                    format!("(line {})", def.line).dimmed()
                );

                // แสดงความสัมพันธ์: ใครเรียกฟังก์ชันนี้ (called by) และฟังก์ชันนี้ไปเรียกใคร (calls)
                if def.kind == SymbolKind::Function || def.kind == SymbolKind::Method {
                    let callers = graph.find_callers_for_def(def);
                    let callees = graph.find_callees_for_def(def);

                    // 1. แสดงจุดที่ถูกเรียกใช้งาน (called by)
                    if !callers.is_empty() {
                        let has_visible_callees = if internal_only {
                            callees.iter().any(|c| c.resolved_def.is_some())
                        } else {
                            !callees.is_empty()
                        };
                        let c_branch = if has_visible_callees { "├──" } else { "└──" };

                        println!(
                            "  {}  {} {} {}",
                            child_indent.dimmed(),
                            c_branch.dimmed(),
                            "called by:".green().bold(),
                            Self::format_callers(&callers, verbose)
                        );
                    }

                    // 2. แสดงฟังก์ชันที่ไปเรียกต่อ (calls) โดยไม่ซ้ำตัวที่ resolve แล้ว
                    let mut seen_targets = std::collections::HashSet::new();
                    let unique_callees: Vec<_> = callees
                        .iter()
                        .filter(|c| !internal_only || c.resolved_def.is_some())
                        .filter(|c| {
                            let key = (
                                c.resolved_def
                                    .as_ref()
                                    .map(|d| (d.file.clone(), d.line)),
                                c.target_name.as_str(),
                            );
                            seen_targets.insert(key)
                        })
                        .collect();

                    if unique_callees.is_empty() {
                        if callers.is_empty() {
                            let msg = if internal_only && !callees.is_empty() {
                                "└── (no internal calls, no callers)"
                            } else {
                                "└── (no calls, no callers)"
                            };
                            println!("  {}  {}", child_indent.dimmed(), msg.dimmed());
                        }
                    } else {
                        for (c_idx, callee) in unique_callees.iter().enumerate() {
                            let is_last_callee = c_idx == unique_callees.len() - 1;
                            let c_branch = if is_last_callee { "└──" } else { "├──" };

                            let target_desc = if let Some(ref res) = callee.resolved_def {
                                format!(
                                    "-> {}:{}",
                                    res.file.file_name().unwrap_or_default().to_string_lossy(),
                                    res.line
                                )
                                .bright_green()
                            } else {
                                "(external / unresolved)".dimmed()
                            };

                            println!(
                                "  {}  {} calls {} {}",
                                child_indent.dimmed(),
                                c_branch.dimmed(),
                                callee.target_name.cyan(),
                                target_desc
                            );
                        }
                    }
                }
            }
            println!();
        }

        // แสดงสถิติสรุป
        let total_files = graph.files.len();
        let total_defs: usize = graph.definitions.values().map(|v| v.len()).sum();
        let total_refs = graph.references.len();

        println!(
            "{}",
            format!(
                "📊 สรุป: สแกน {total_files} ไฟล์ | พบ {total_defs} คำนิยาม | มีการเรียกใช้งาน {total_refs} จุด"
            )
            .bright_black()
        );
        if !internal_only && total_refs > 0 {
            println!(
                "{}",
                "💡 เคล็ดลับ: เพิ่ม -i (--internal-only) เพื่อซ่อนฟังก์ชันภายนอกที่ไม่ได้สร้างเอง"
                    .dimmed()
            );
        }
        println!();
    }

    /// แสดงความสัมพันธ์เจาะลึกของ Symbol ตัวเดียว
    pub fn print_symbol_detail(graph: &ProjectGraph, symbol_name: &str, internal_only: bool) {
        println!();
        println!(
            "{}",
            "══════════════════════════════════════════════════════════"
                .bright_blue()
        );
        println!(
            "  {} {}",
            "🎯 เจาะลึกความสัมพันธ์ของ Symbol:".bold().white(),
            symbol_name.bold().bright_yellow()
        );
        println!(
            "{}",
            "══════════════════════════════════════════════════════════"
                .bright_blue()
        );

        // 1. ตรวจสอบว่ามีการนิยามที่ไหนบ้าง
        let defs = graph.find_definitions(symbol_name);
        if defs.is_empty() {
            println!(
                "\n⚠️ ไม่พบนิยามของ '{symbol_name}' ในโค้ดที่สแกน (อาจเป็น Built-in หรือ External Library)"
            );
        } else {
            println!("\n📌 {}", "ตำแหน่งที่นิยาม (Definitions):".bold());
            for def in defs {
                let badge = match def.kind {
                    SymbolKind::Function => format!("[{}]", def.kind.badge()).cyan(),
                    SymbolKind::Method => format!("[{}]", def.kind.badge()).blue(),
                    SymbolKind::Variable => format!("[{}]", def.kind.badge()).yellow(),
                };
                let scope = def
                    .scope
                    .as_ref()
                    .map(|s| format!(" (in class {s})"))
                    .unwrap_or_default();
                println!(
                    "   • {} {} {}:{}{}",
                    badge,
                    def.name.bold(),
                    def.file.display().to_string().bright_blue(),
                    def.line.to_string().yellow(),
                    scope.dimmed()
                );
            }
        }

        // 2. ขาเข้า: ใครเรียก Symbol นี้บ้าง (Callers)
        let callers = graph.find_callers(symbol_name);
        println!("\n📥 {}", "ใครเรียกใช้งานบ้าง? (Incoming / Callers):".bold());
        if callers.is_empty() {
            println!(
                "   {}",
                "└── ไม่มีใครเรียกใช้งาน (อาจเป็น Entrypoint, Handler หรือโค้ดที่ไม่ได้ใช้)".dimmed()
            );
        } else {
            for (idx, caller) in callers.iter().enumerate() {
                let is_last = idx == callers.len() - 1;
                let branch = if is_last { "└──" } else { "├──" };
                println!(
                    "   {} {} ({}:{})",
                    branch.dimmed(),
                    caller.caller_name.bright_cyan().bold(),
                    caller.file.display().to_string().dimmed(),
                    caller.line.to_string().yellow()
                );
            }
        }

        // 3. ขาออก: ถ้า Symbol นี้เป็นฟังก์ชัน มันไปเรียกใครต่อบ้าง (Callees)
        let all_callees = graph.find_callees(symbol_name);
        let hidden_external = all_callees
            .iter()
            .filter(|c| c.resolved_def.is_none())
            .count();
        let callees: Vec<_> = all_callees
            .into_iter()
            .filter(|c| !internal_only || c.resolved_def.is_some())
            .collect();

        println!("\n📤 {}", "ฟังก์ชันนี้ไปเรียกใครบ้าง? (Outgoing / Callees):".bold());
        if callees.is_empty() {
            let msg = if internal_only && hidden_external > 0 {
                format!(
                    "└── ไม่มีการเรียกฟังก์ชันภายในโปรเจกต์ (ซ่อนฟังก์ชันภายนอก {hidden_external} จุด ด้วย -i)"
                )
            } else {
                "└── ไม่มีการเรียกฟังก์ชันอื่นต่อ".to_string()
            };
            println!("   {}", msg.dimmed());
        } else {
            for (idx, callee) in callees.iter().enumerate() {
                let is_last = idx == callees.len() - 1;
                let branch = if is_last { "└──" } else { "├──" };

                let target_loc = if let Some(ref res) = callee.resolved_def {
                    format!("({}:{})", res.file.display(), res.line).bright_green()
                } else {
                    "(external / unresolved)".dimmed()
                };

                println!(
                    "   {} calls {} (at line {}) {}",
                    branch.dimmed(),
                    callee.target_name.bright_magenta().bold(),
                    callee.call_line.to_string().yellow(),
                    target_loc
                );
            }
            if internal_only && hidden_external > 0 {
                println!(
                    "   {}",
                    format!("(ซ่อนฟังก์ชันภายนอกที่ไม่ได้สร้างเอง {hidden_external} จุด)").dimmed()
                );
            } else if !internal_only && hidden_external > 0 {
                println!(
                    "   {}",
                    format!(
                        "💡 มีฟังก์ชันภายนอก {hidden_external} จุด — ใช้ -i เพื่อซ่อนฟังก์ชันที่ไม่ได้สร้างเอง"
                    )
                    .dimmed()
                );
            }
        }

        println!();
    }

    /// แสดงสายการเรียกต่อเนื่องแบบ Call Tree สำหรับ Symbol ที่ระบุ
    pub fn print_symbol_tree(
        graph: &ProjectGraph,
        symbol_name: &str,
        max_depth: usize,
        internal_only: bool,
    ) {
        println!();
        println!(
            "🌳 {} {} (max depth: {})",
            "Call Tree for:".bold().white(),
            symbol_name.bright_cyan().bold(),
            max_depth.to_string().yellow()
        );
        let defs = graph.find_definitions(symbol_name);
        for def in &defs {
            println!(
                "   {} {}:{}",
                "📍".dimmed(),
                def.file.display().to_string().bright_blue(),
                def.line.to_string().yellow()
            );
        }
        println!();

        let mut path = std::collections::HashSet::new();
        path.insert(symbol_name.to_string());
        if defs.len() == 1 {
            path.insert(defs[0].qualified_name());
        }
        Self::print_tree_children(graph, symbol_name, "", 1, max_depth, internal_only, &mut path);
        println!();
    }

    fn print_tree_children(
        graph: &ProjectGraph,
        caller: &str,
        prefix: &str,
        depth: usize,
        max_depth: usize,
        internal_only: bool,
        path: &mut std::collections::HashSet<String>,
    ) {
        if depth > max_depth {
            return;
        }

        let mut seen = std::collections::HashSet::new();
        let callees: Vec<_> = graph
            .find_callees(caller)
            .into_iter()
            .filter(|c| !internal_only || c.resolved_def.is_some())
            .filter(|c| seen.insert(c.target_name.clone()))
            .collect();

        for (idx, callee) in callees.iter().enumerate() {
            let is_last = idx == callees.len() - 1;
            let branch = if is_last { "└──" } else { "├──" };
            let next_prefix = format!("{}{}", prefix, if is_last { "    " } else { "│   " });

            let loc = if let Some(ref res) = callee.resolved_def {
                format!(
                    "({}:{})",
                    res.file.file_name().unwrap_or_default().to_string_lossy(),
                    res.line
                )
                .bright_green()
            } else {
                "(external)".dimmed()
            };

            let (display_name, recurse_key) = if let Some(ref res) = callee.resolved_def {
                (res.qualified_name(), res.qualified_name())
            } else {
                (callee.target_name.clone(), callee.target_name.clone())
            };

            if path.contains(&recurse_key) {
                println!(
                    "{}{} {} {} {}",
                    prefix.dimmed(),
                    branch.dimmed(),
                    display_name.bright_magenta().bold(),
                    loc,
                    "[🔄 cycle]".red().bold()
                );
                continue;
            }

            println!(
                "{}{} {} {}",
                prefix.dimmed(),
                branch.dimmed(),
                display_name.bright_cyan().bold(),
                loc
            );

            if callee.resolved_def.is_some() {
                if depth == max_depth {
                    let has_more = graph
                        .find_callees(&recurse_key)
                        .into_iter()
                        .any(|c| !internal_only || c.resolved_def.is_some());
                    if has_more {
                        println!("{}{}", next_prefix.dimmed(), "└── ... (max depth)".dimmed());
                    }
                } else {
                    path.insert(recurse_key.clone());
                    Self::print_tree_children(
                        graph,
                        &recurse_key,
                        &next_prefix,
                        depth + 1,
                        max_depth,
                        internal_only,
                        path,
                    );
                    path.remove(&recurse_key);
                }
            }
        }
    }

    /// แสดงแผนผังจำแนกบทบาทฟังก์ชันและความเสี่ยงจากการผูกมัด (Role + Coupling Heat Map)
    pub fn print_hierarchy_levels(
        graph: &ProjectGraph,
        compact: bool,
        verbose: bool,
        filter: &HierarchyFilter,
    ) {
        let report = graph.compute_hierarchy();

        println!();
        println!(
            "{}",
            "╔══════════════════════════════════════════════════════════╗"
                .bright_blue()
        );
        println!(
            "{}  {}",
            "║".bright_blue(),
            "🧭 แผนผังจำแนกบทบาท & Coupling Heat Map"
                .bold()
                .white()
        );
        println!(
            "{}",
            "╚══════════════════════════════════════════════════════════╝"
                .bright_blue()
        );
        println!();

        Self::print_hierarchy_summary(&report);

        println!("{}", "💡 คำแนะนำในการไล่อ่าน:".bold().yellow());
        println!("  • {} เริ่มจาก 🚀 Entry Points แล้วตามผ่าน 🕸️ Hubs / 📡 Dispatchers", "Top-Down:".cyan().bold());
        println!("  • {} เริ่มจาก 🍃 Leaves / 🔁 Utilities ที่ถูกเรียกใช้งานบ่อย", "Bottom-Up:".green().bold());
        println!(
            "  • {} 🔴 Critical (กระทบสูง) | 🟡 Important (ควรระวัง) | 🟢 Simple (ปลอดภัย) | 🔄 Cyclic (เรียกวน)",
            "Heat Map:".bold()
        );
        println!(
            "  • {}",
            format!("Dynamic Thresholds: T_high = {}, T_low = {}", report.t_high, report.t_low).dimmed()
        );
        println!();

        let sections: [(&str, &[FunctionTierInfo], &str); 7] = [
            (
                &"🚀 [Entry Points] จุดเริ่มต้นระบบ (in=0, out>0)".bold().bright_green().to_string(),
                &report.entry_points,
                if filter.is_active() { "" } else { "ไม่พบ Entry Point ชัดเจน (อาจมีการเรียกเป็นวงกลม)" },
            ),
            (
                &"🕸️  [Hubs] ฟังก์ชันใจกลาง (in≥high, out≥high — สำคัญมาก)".bold().bright_red().to_string(),
                &report.hubs,
                "",
            ),
            (
                &"📡 [Dispatchers] ตัวกระจายงาน (in<low, out≥high)".bold().bright_yellow().to_string(),
                &report.dispatchers,
                "",
            ),
            (
                &"🔁 [Shared Utilities] ฟังก์ชันใช้ร่วมกัน (in≥high, out<low)".bold().bright_magenta().to_string(),
                &report.utilities,
                "",
            ),
            (
                &"🧩 [Bridges] ตัวเชื่อมตรงกลาง (Intermediate)".bold().yellow().to_string(),
                &report.bridges,
                "",
            ),
            (
                &"🍃 [Leaves] ฟังก์ชันปลายทาง (out=0 — ไม่เรียกใครต่อ)".bold().bright_cyan().to_string(),
                &report.leaves,
                if filter.is_active() { "" } else { "ไม่มีฟังก์ชันระดับ Leaf" },
            ),
            (
                &"📦 [Isolated] ฟังก์ชันอิสระ (in=0, out=0)".bold().bright_black().to_string(),
                &report.isolated,
                "",
            ),
        ];

        let mut printed_any = false;
        for (title, items, empty_msg) in sections {
            let filtered: Vec<&FunctionTierInfo> = items.iter().filter(|i| filter.matches(i)).collect();
            if filtered.is_empty() && empty_msg.is_empty() {
                continue;
            }
            printed_any = true;
            Self::print_role_section(title, &filtered, empty_msg, compact, verbose);
        }

        if !printed_any {
            println!("  {}", "ไม่พบฟังก์ชันที่ตรงตามเงื่อนไขตัวกรอง".dimmed());
            println!();
        }
    }

    fn print_hierarchy_summary(report: &crate::analyzer::HierarchyReport) {
        let mut all: Vec<&FunctionTierInfo> = report
            .entry_points
            .iter()
            .chain(report.intermediate.iter())
            .chain(report.leaves.iter())
            .chain(report.isolated.iter())
            .collect();

        let total = all.len();
        let critical_count = all.iter().filter(|f| f.heat == CouplingHeat::Critical).count();
        let cyclic_count = all.iter().filter(|f| f.is_cyclic).count();

        println!(
            "📊 {} {} ฟังก์ชัน | 🔴 Critical: {} | 🔄 Cyclic: {}",
            "สรุปภาพรวม:".bold(),
            total.to_string().bold(),
            critical_count.to_string().red().bold(),
            cyclic_count.to_string().yellow().bold()
        );

        all.sort_by(|a, b| b.coupling_score.cmp(&a.coupling_score).then(a.def.name.cmp(&b.def.name)));
        let hotspots: Vec<String> = all
            .into_iter()
            .filter(|f| f.coupling_score > 0)
            .take(3)
            .map(|f| format!("{} ({})", f.def.name.bold(), f.coupling_score.to_string().red()))
            .collect();

        if !hotspots.is_empty() {
            println!("🔥 {} {}", "Top Hotspots:".bold().red(), hotspots.join(", "));
        }
        println!();
    }

    fn print_role_section(
        title: &str,
        items: &[&FunctionTierInfo],
        empty_msg: &str,
        compact: bool,
        verbose: bool,
    ) {
        println!("{title}");
        if items.is_empty() {
            if !empty_msg.is_empty() {
                println!("  {}", format!("└── {empty_msg}").dimmed());
            }
            println!();
            return;
        }

        for (idx, item) in items.iter().enumerate() {
            let is_last = idx == items.len() - 1;
            let branch = if is_last { "└──" } else { "├──" };
            let child_indent = if is_last { "    " } else { "│   " };

            let heat_icon = match item.heat {
                CouplingHeat::Critical => "🔴",
                CouplingHeat::Important => "🟡",
                CouplingHeat::Simple => "🟢",
                CouplingHeat::Isolated => "⚪",
            };

            let scope = item
                .def
                .scope
                .as_ref()
                .map(|s| format!("{}.", s.dimmed()))
                .unwrap_or_default();

            let level_badge = if item.level > 1 {
                format!(" {}", format!("[L{}]", item.level).magenta())
            } else {
                String::new()
            };

            let cyclic_badge = if item.is_cyclic {
                format!(" {}", "[🔄 Cyclic]".red().bold())
            } else {
                String::new()
            };

            let metrics = format!(
                "(in:{}, out:{}, coupling:{})",
                item.callers_count, item.callees_count, item.coupling_score
            )
            .dimmed();

            println!(
                "  {} {} {}{} ({}:{}){}{} {}",
                branch.dimmed(),
                heat_icon,
                scope,
                item.def.name.bold(),
                item.def.file.display().to_string().bright_blue(),
                item.def.line.to_string().yellow(),
                level_badge,
                cyclic_badge,
                metrics
            );

            if compact {
                continue;
            }

            let has_callers = !item.callers.is_empty();
            let has_callees = !item.callees.is_empty();

            if has_callers {
                let branch_callers = if has_callees { "├──" } else { "└──" };
                println!(
                    "  {}  {} {} {}",
                    child_indent.dimmed(),
                    branch_callers.dimmed(),
                    "called by:".green().bold(),
                    Self::format_callers(&item.callers, verbose)
                );
            }

            if has_callees {
                println!(
                    "  {}  └── {} {}",
                    child_indent.dimmed(),
                    "calls:".cyan().bold(),
                    Self::format_callees_inline(&item.callees, verbose)
                );
            }
        }
        println!();
    }

    /// คัดเลือกฟังก์ชันสำหรับ Export (รองรับทั้ง Filter และ -s <symbol> [--tree])
    fn select_export_functions<'a>(
        report: &'a crate::analyzer::HierarchyReport,
        filter: &HierarchyFilter,
        symbol: Option<&str>,
        max_depth: usize,
    ) -> Vec<&'a FunctionTierInfo> {
        let all: Vec<&FunctionTierInfo> = report
            .entry_points
            .iter()
            .chain(report.intermediate.iter())
            .chain(report.leaves.iter())
            .chain(report.isolated.iter())
            .collect();

        let selected: Vec<&FunctionTierInfo> = if let Some(sym) = symbol {
            let by_key: std::collections::HashMap<(&std::path::PathBuf, usize), &FunctionTierInfo> =
                all.iter().map(|f| ((&f.def.file, f.def.line), *f)).collect();

            let mut visited = std::collections::HashSet::new();
            let mut queue = std::collections::VecDeque::new();
            let has_scope = sym.contains('.');

            for f in &all {
                let matched = if has_scope {
                    f.def.qualified_name() == sym
                } else {
                    f.def.name == sym
                };
                if matched {
                    let k = (&f.def.file, f.def.line);
                    if visited.insert(k) {
                        queue.push_back((k, 0usize));
                    }
                }
            }

            while let Some((curr_key, d)) = queue.pop_front() {
                if d >= max_depth {
                    continue;
                }
                if let Some(info) = by_key.get(&curr_key) {
                    for (cf, cl) in &info.callee_keys {
                        let next_key = (cf, *cl);
                        if by_key.contains_key(&next_key) && visited.insert(next_key) {
                            queue.push_back((next_key, d + 1));
                        }
                    }
                }
            }

            all.into_iter()
                .filter(|f| visited.contains(&(&f.def.file, f.def.line)))
                .collect()
        } else {
            all
        };

        if filter.is_active() {
            selected.into_iter().filter(|f| filter.matches(f)).collect()
        } else {
            selected
        }
    }

    /// ส่งออกแผนผังความสัมพันธ์เป็น Mermaid flowchart
    pub fn print_mermaid(
        graph: &ProjectGraph,
        filter: &HierarchyFilter,
        symbol: Option<&str>,
        max_depth: usize,
    ) {
        let report = graph.compute_hierarchy();
        let all = Self::select_export_functions(&report, filter, symbol, max_depth);

        let id_map: std::collections::HashMap<(&std::path::PathBuf, usize), String> = all
            .iter()
            .enumerate()
            .map(|(i, f)| ((&f.def.file, f.def.line), format!("fn_{i}")))
            .collect();

        println!("flowchart TD");
        println!("    classDef critical fill:#fee2e2,stroke:#dc2626,color:#7f1d1d");
        println!("    classDef important fill:#fef3c7,stroke:#d97706,color:#78350f");
        println!("    classDef simple fill:#dcfce7,stroke:#16a34a,color:#14532d");
        println!("    classDef isolated fill:#f3f4f6,stroke:#6b7280,color:#374151");

        for f in &all {
            let id = &id_map[&(&f.def.file, f.def.line)];
            let cls = match f.heat {
                CouplingHeat::Critical => "critical",
                CouplingHeat::Important => "important",
                CouplingHeat::Simple => "simple",
                CouplingHeat::Isolated => "isolated",
            };
            let label = f.def.qualified_name().replace('"', "'");
            println!(
                "    {}[\"{} (in:{}, out:{})\"]:::{}",
                id, label, f.callers_count, f.callees_count, cls
            );
        }

        for f in &all {
            let from = &id_map[&(&f.def.file, f.def.line)];
            for (c_file, c_line) in &f.callee_keys {
                if let Some(to) = id_map.get(&(c_file, *c_line)) {
                    println!("    {from} --> {to}");
                }
            }
        }
    }

    /// ส่งออกข้อมูลความสัมพันธ์เป็น JSON
    pub fn print_json(
        graph: &ProjectGraph,
        filter: &HierarchyFilter,
        symbol: Option<&str>,
        max_depth: usize,
    ) {
        let report = graph.compute_hierarchy();
        let all = Self::select_export_functions(&report, filter, symbol, max_depth);

        println!("{{");
        println!("  \"t_high\": {},", report.t_high);
        println!("  \"t_low\": {},", report.t_low);
        println!("  \"functions\": [");
        for (idx, f) in all.iter().enumerate() {
            let comma = if idx + 1 < all.len() { "," } else { "" };
            let heat_str = match f.heat {
                CouplingHeat::Critical => "Critical",
                CouplingHeat::Important => "Important",
                CouplingHeat::Simple => "Simple",
                CouplingHeat::Isolated => "Isolated",
            };
            let scope_json = match &f.def.scope {
                Some(s) => format!("\"{}\"", Self::json_escape(s)),
                None => "null".to_string(),
            };
            let calls_json: Vec<String> = f
                .callees
                .iter()
                .map(|c| format!("\"{}\"", Self::json_escape(c)))
                .collect();
            println!(
                "    {{\"name\": \"{}\", \"scope\": {}, \"qualified_name\": \"{}\", \"file\": \"{}\", \"line\": {}, \"role\": \"{}\", \"heat\": \"{}\", \"level\": {}, \"in\": {}, \"out\": {}, \"coupling_score\": {}, \"is_cyclic\": {}, \"calls\": [{}]}}{}",
                Self::json_escape(&f.def.name),
                scope_json,
                Self::json_escape(&f.def.qualified_name()),
                Self::json_escape(&f.def.file.to_string_lossy()),
                f.def.line,
                f.role.label(),
                heat_str,
                f.level,
                f.callers_count,
                f.callees_count,
                f.coupling_score,
                f.is_cyclic,
                calls_json.join(", "),
                comma
            );
        }
        println!("  ]");
        println!("}}");
    }

    fn json_escape(s: &str) -> String {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CallStyle, FileAnalysis, SymbolDef, SymbolRef};
    use std::path::PathBuf;

    #[test]
    fn select_export_functions_supports_symbol_tree_and_role_filter() {
        let mut graph = ProjectGraph::default();
        graph.add_file_analysis(FileAnalysis {
            file_path: PathBuf::from("app.rs"),
            language: "Rust",
            definitions: vec![
                SymbolDef {
                    name: "main".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 1,
                    scope: None,
                },
                SymbolDef {
                    name: "step1".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 5,
                    scope: None,
                },
                SymbolDef {
                    name: "step2".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 9,
                    scope: None,
                },
                SymbolDef {
                    name: "unused".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 13,
                    scope: None,
                },
            ],
            references: vec![
                SymbolRef {
                    target_name: "step1".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 2,
                    caller_name: Some("main".to_string()),
                    caller_scope: None,
                    qualifier: None,
                    call_style: CallStyle::Direct,
                },
                SymbolRef {
                    target_name: "step2".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("app.rs"),
                    line: 6,
                    caller_name: Some("step1".to_string()),
                    caller_scope: None,
                    qualifier: None,
                    call_style: CallStyle::Direct,
                },
            ],
        });

        let report = graph.compute_hierarchy();
        let no_filter = HierarchyFilter::default();

        // depth = 1 จาก main ควรได้ main + step1 (ไม่รวม step2 และ unused)
        let d1: Vec<String> = TerminalPrinter::select_export_functions(&report, &no_filter, Some("main"), 1)
            .into_iter()
            .map(|f| f.def.qualified_name())
            .collect();
        assert!(d1.contains(&"main".to_string()));
        assert!(d1.contains(&"step1".to_string()));
        assert!(!d1.contains(&"step2".to_string()));
        assert!(!d1.contains(&"unused".to_string()));

        // depth = 2 จาก main + กรองเฉพาะ Leaf ควรได้เฉพาะ step2
        let leaf_filter = HierarchyFilter {
            roles: vec![FunctionRole::Leaf],
            ..Default::default()
        };
        let d2_leaf: Vec<String> = TerminalPrinter::select_export_functions(&report, &leaf_filter, Some("main"), 2)
            .into_iter()
            .map(|f| f.def.qualified_name())
            .collect();
        assert_eq!(d2_leaf, vec!["step2".to_string()]);
    }
}
