use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::model::{CallStyle, FileAnalysis, SymbolDef, SymbolKind, SymbolRef};
use crate::parser::parse_file;

/// สรุปความสัมพันธ์ของทั้งโปรเจกต์
#[derive(Debug, Default)]
pub struct ProjectGraph {
    /// ข้อมูลแต่ละไฟล์ที่ parse ผ่าน
    pub files: Vec<FileAnalysis>,
    /// สารบัญ Symbol: ชื่อ Symbol -> รายการที่ประกาศ (อาจซ้ำกันคนละไฟล์)
    pub definitions: HashMap<String, Vec<SymbolDef>>,
    /// รายการการเรียก/อ้างอิงทั้งหมด
    pub references: Vec<SymbolRef>,
}

/// ข้อมูลผู้เรียก (Caller)
#[derive(Debug, Clone)]
pub struct CallerInfo {
    pub caller_name: String,
    pub file: PathBuf,
    pub line: usize,
}

/// ข้อมูลผู้ถูกเรียก (Callee)
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CalleeInfo {
    pub target_name: String,
    pub kind: SymbolKind,
    pub call_file: PathBuf,
    pub call_line: usize,
    /// ถ้า Symbol นี้มีการนิยามอยู่ในโปรเจกต์ จะมีพิกัดของ Definition ด้วย
    pub resolved_def: Option<SymbolDef>,
}

impl ProjectGraph {
    /// สแกนไฟล์เดี่ยว หรือโฟลเดอร์ทั้งหมด
    #[allow(dead_code)]
    pub fn scan(target_path: &Path) -> Result<Self, String> {
        Self::scan_with_excludes(target_path, &[])
    }

    /// สแกนไฟล์เดี่ยว หรือโฟลเดอร์ทั้งหมด พร้อมรายการโฟลเดอร์/แพทเทิร์นที่ต้องการข้าม
    pub fn scan_with_excludes(target_path: &Path, excludes: &[String]) -> Result<Self, String> {
        let mut graph = ProjectGraph::default();

        if target_path.is_file() {
            if let Some(analysis) = parse_file(target_path)? {
                graph.add_file_analysis(analysis);
            }
        } else if target_path.is_dir() {
            for entry in WalkDir::new(target_path)
                .follow_links(true)
                .into_iter()
                .filter_entry(|e| {
                    let name = e.file_name().to_string_lossy();
                    // ข้าม hidden folder และโฟลเดอร์ build/dependencies มาตรฐาน
                    let is_default_ignored = name.starts_with('.')
                        || matches!(
                            name.as_ref(),
                            "node_modules" | "venv" | ".venv" | "target" | "build" | "dist" | "out" | "vendor"
                        )
                        || name.starts_with("cmake-build-");

                    if is_default_ignored {
                        return false;
                    }

                    let path_str = e.path().to_string_lossy();
                    !excludes
                        .iter()
                        .any(|pat| !pat.is_empty() && (name == pat.as_str() || path_str.contains(pat.as_str())))
                })
            {
                let entry = match entry {
                    Ok(e) => e,
                    Err(_) => continue,
                };

                if entry.file_type().is_file() {
                    if let Ok(Some(analysis)) = parse_file(entry.path()) {
                        graph.add_file_analysis(analysis);
                    }
                }
            }
        } else {
            return Err(format!("ไม่พบเส้นทาง {target_path:?}"));
        }

        Ok(graph)
    }

    /// เพิ่มผลลัพธ์ของแต่ละไฟล์เข้า Graph
    pub fn add_file_analysis(&mut self, analysis: FileAnalysis) {
        for def in &analysis.definitions {
            self.definitions
                .entry(def.name.clone())
                .or_default()
                .push(def.clone());
        }

        self.references.extend(analysis.references.clone());
        self.files.push(analysis);
    }

    /// ค้นหา Definition ที่เหมาะสมที่สุดสำหรับ Reference โดยให้ความสำคัญกับชนิด Symbol, Qualifier, ไฟล์ และ Scope
    fn resolve_def_for_ref(&self, r: &SymbolRef) -> Option<SymbolDef> {
        let defs = self.definitions.get(&r.target_name)?;
        let is_callable_ref = r.kind != SymbolKind::Variable;

        let candidates: Vec<&SymbolDef> = defs
            .iter()
            .filter(|d| {
                if is_callable_ref {
                    d.kind == SymbolKind::Function || d.kind == SymbolKind::Method
                } else {
                    d.kind == SymbolKind::Variable
                }
            })
            .collect();

        let pick_best = |filter_fn: &dyn Fn(&SymbolDef) -> bool, prefer_top_level: bool| -> Option<SymbolDef> {
            let pool: Vec<&SymbolDef> = candidates.iter().copied().filter(|d| filter_fn(d)).collect();
            if let Some(ref c_scope) = r.caller_scope {
                if let Some(d) = pool.iter().find(|d| d.file == r.file && d.scope.as_ref() == Some(c_scope)) {
                    return Some((*d).clone());
                }
            }
            if let Some(d) = pool.iter().find(|d| d.file == r.file) {
                return Some((*d).clone());
            }
            if prefer_top_level {
                if let Some(d) = pool.iter().find(|d| d.scope.is_none()) {
                    return Some((*d).clone());
                }
            }
            pool.first().map(|d| (*d).clone())
        };

        match r.call_style {
            CallStyle::ScopedPath => {
                match r.qualifier.as_deref().and_then(|q| q.rsplit("::").next()) {
                    Some("Self" | "self") => pick_best(&|d| d.scope == r.caller_scope, false),
                    Some("crate" | "super") | None => pick_best(&|d| d.scope.is_none(), false),
                    Some(seg) => pick_best(&|d| d.scope.as_deref() == Some(seg), false).or_else(|| {
                        pick_best(
                            &|d| {
                                d.scope.is_none()
                                    && d.file.file_stem().and_then(|s| s.to_str()) == Some(seg)
                            },
                            false,
                        )
                    }),
                }
            }
            CallStyle::Method => {
                if matches!(r.qualifier.as_deref(), Some("self" | "this")) {
                    pick_best(&|d| d.kind == SymbolKind::Method && d.scope == r.caller_scope, false)
                } else {
                    pick_best(&|d| d.kind == SymbolKind::Method, false)
                }
            }
            CallStyle::Direct => pick_best(&|_| true, true),
        }
    }

    fn format_caller_label(r: &SymbolRef) -> String {
        match (&r.caller_scope, &r.caller_name) {
            (Some(s), Some(n)) => format!("{s}.{n}"),
            (None, Some(n)) => n.clone(),
            _ => "<top-level / global>".to_string(),
        }
    }

    fn collect_callers<F>(&self, req_name: &str, matches_ref: F) -> Vec<CallerInfo>
    where
        F: Fn(&SymbolRef) -> bool,
    {
        let mut callers = Vec::new();
        let mut seen = HashSet::new();

        for r in &self.references {
            if r.target_name != req_name || !matches_ref(r) {
                continue;
            }
            let caller_label = Self::format_caller_label(r);
            let key = (caller_label.clone(), r.file.clone(), r.line);
            if seen.insert(key) {
                callers.push(CallerInfo {
                    caller_name: caller_label,
                    file: r.file.clone(),
                    line: r.line,
                });
            }
        }

        callers
    }

    fn collect_callees<F>(&self, matches_caller: F) -> Vec<CalleeInfo>
    where
        F: Fn(&SymbolRef) -> bool,
    {
        let mut callees = Vec::new();
        let mut seen = HashSet::new();

        for r in &self.references {
            if !matches_caller(r) {
                continue;
            }
            let key = (r.target_name.clone(), r.file.clone(), r.line);
            if seen.insert(key) {
                callees.push(CalleeInfo {
                    target_name: r.target_name.clone(),
                    kind: r.kind,
                    call_file: r.file.clone(),
                    call_line: r.line,
                    resolved_def: self.resolve_def_for_ref(r),
                });
            }
        }

        callees
    }

    /// ค้นหาผู้เรียกของ Definition เฉพาะตัว (จับคู่ด้วย file + line ที่ resolve แล้ว)
    pub fn find_callers_for_def(&self, def: &SymbolDef) -> Vec<CallerInfo> {
        self.collect_callers(&def.name, |r| {
            self.resolve_def_for_ref(r)
                .is_some_and(|res| res.file == def.file && res.line == def.line)
        })
    }

    /// ค้นหาผู้ถูกเรียกของ Definition เฉพาะตัว (กรองตาม file + scope + name ของผู้เรียก)
    pub fn find_callees_for_def(&self, def: &SymbolDef) -> Vec<CalleeInfo> {
        self.collect_callees(|r| {
            r.file == def.file
                && r.caller_name.as_deref() == Some(def.name.as_str())
                && r.caller_scope == def.scope
        })
    }

    /// ค้นหาว่าใครเรียก Symbol นี้บ้าง (Callers: Who calls X?)
    pub fn find_callers(&self, symbol_name: &str) -> Vec<CallerInfo> {
        let (req_scope, req_name) = match symbol_name.split_once('.') {
            Some((s, n)) => (Some(s), n),
            None => (None, symbol_name),
        };
        let has_internal_callable = self.definitions.get(req_name).is_some_and(|defs| {
            defs.iter()
                .any(|d| d.kind == SymbolKind::Function || d.kind == SymbolKind::Method)
        });

        self.collect_callers(req_name, |r| {
            if let Some(scope) = req_scope {
                self.resolve_def_for_ref(r)
                    .and_then(|d| d.scope)
                    .as_deref()
                    == Some(scope)
            } else if has_internal_callable
                && r.call_style == CallStyle::ScopedPath
                && self.resolve_def_for_ref(r).is_none()
            {
                // เช่น Cli::parse() ไม่ควรไปปนกับ UniversalCStyleParser::parse()
                false
            } else {
                true
            }
        })
    }

    /// ค้นหาว่า Symbol นี้ไปเรียกใครบ้าง (Callees: What does X call?)
    pub fn find_callees(&self, caller_name: &str) -> Vec<CalleeInfo> {
        let (req_scope, req_name) = match caller_name.split_once('.') {
            Some((s, n)) => (Some(s), n),
            None => (None, caller_name),
        };

        self.collect_callees(|r| {
            r.caller_name.as_deref() == Some(req_name)
                && req_scope.is_none_or(|s| r.caller_scope.as_deref() == Some(s))
        })
    }

    /// ค้นหา Definition ทั้งหมดที่ตรงกับชื่อ Symbol (รองรับทั้ง `name` และ `Scope.name`)
    pub fn find_definitions(&self, symbol_name: &str) -> Vec<&SymbolDef> {
        if let Some((req_scope, req_name)) = symbol_name.split_once('.') {
            return self
                .definitions
                .get(req_name)
                .map(|defs| {
                    defs.iter()
                        .filter(|d| d.scope.as_deref() == Some(req_scope))
                        .collect()
                })
                .unwrap_or_default();
        }
        self.definitions
            .get(symbol_name)
            .map(|defs| defs.iter().collect())
            .unwrap_or_default()
    }

    /// ค้นหา Symbol ทั้งหมดที่มีการนิยาม
    pub fn get_all_definitions(&self) -> Vec<&SymbolDef> {
        let mut all: Vec<&SymbolDef> = self.definitions.values().flatten().collect();
        all.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
        all
    }

    /// คำนวณลำดับชั้น (Hierarchy Levels) ของฟังก์ชันทั้งหมดในโปรเจกต์
    pub fn compute_hierarchy(&self) -> HierarchyReport {
        type NodeKey = (PathBuf, usize);

        let mut report = HierarchyReport::default();
        let all_defs = self.get_all_definitions();

        // กรองเฉพาะ Function และ Method
        let func_defs: Vec<&SymbolDef> = all_defs
            .into_iter()
            .filter(|d| d.kind == SymbolKind::Function || d.kind == SymbolKind::Method)
            .collect();

        let func_map: HashMap<NodeKey, &SymbolDef> = func_defs
            .iter()
            .map(|d| ((d.file.clone(), d.line), *d))
            .collect();

        // ดัชนีช่วยหา caller NodeKey จาก (file, scope, name) และ (file, name)
        let mut by_file_scope_name: HashMap<(PathBuf, Option<String>, String), NodeKey> =
            HashMap::new();
        let mut by_file_name: HashMap<(PathBuf, String), NodeKey> = HashMap::new();
        for def in &func_defs {
            let key = (def.file.clone(), def.line);
            by_file_scope_name.insert(
                (def.file.clone(), def.scope.clone(), def.name.clone()),
                key.clone(),
            );
            by_file_name
                .entry((def.file.clone(), def.name.clone()))
                .or_insert(key);
        }

        // คำนวณ In-Degree และ Out-Degree จาก Edge ภายในโปรเจกต์โดยอ้างอิง NodeKey (file, line) เพื่อไม่ให้ชื่อซ้ำชนกัน
        let mut in_callers_set: HashMap<NodeKey, HashSet<NodeKey>> = HashMap::new();
        let mut out_callees_map: HashMap<NodeKey, Vec<NodeKey>> = HashMap::new();
        let mut out_callees_seen: HashMap<NodeKey, HashSet<NodeKey>> = HashMap::new();
        let mut callers_info_map: HashMap<NodeKey, Vec<CallerInfo>> = HashMap::new();
        let mut callers_info_seen: HashMap<NodeKey, HashSet<(String, PathBuf, usize)>> =
            HashMap::new();

        for r in &self.references {
            let Some(resolved) = self.resolve_def_for_ref(r) else {
                continue;
            };
            let target_key = (resolved.file.clone(), resolved.line);
            if !func_map.contains_key(&target_key) {
                continue;
            }

            let caller_label = match (&r.caller_scope, &r.caller_name) {
                (Some(s), Some(n)) => format!("{s}.{n}"),
                (None, Some(n)) => n.clone(),
                _ => "<top-level / global>".to_string(),
            };
            let info_key = (caller_label.clone(), r.file.clone(), r.line);
            if callers_info_seen
                .entry(target_key.clone())
                .or_default()
                .insert(info_key)
            {
                callers_info_map
                    .entry(target_key.clone())
                    .or_default()
                    .push(CallerInfo {
                        caller_name: caller_label,
                        file: r.file.clone(),
                        line: r.line,
                    });
            }

            if let Some(ref c_name) = r.caller_name {
                let caller_key = by_file_scope_name
                    .get(&(r.file.clone(), r.caller_scope.clone(), c_name.clone()))
                    .or_else(|| by_file_name.get(&(r.file.clone(), c_name.clone())))
                    .cloned();

                if let Some(ck) = caller_key {
                    in_callers_set
                        .entry(target_key.clone())
                        .or_default()
                        .insert(ck.clone());
                    if out_callees_seen
                        .entry(ck.clone())
                        .or_default()
                        .insert(target_key.clone())
                    {
                        out_callees_map.entry(ck).or_default().push(target_key);
                    }
                }
            }
        }

        // คำนวณ Dynamic Thresholds (T_high, T_low) จาก median ของ degree ที่ > 0
        let mut non_zero_degrees: Vec<usize> = Vec::new();
        for def in &func_defs {
            let key = (def.file.clone(), def.line);
            let in_d = in_callers_set.get(&key).map(|s| s.len()).unwrap_or(0);
            let out_d = out_callees_map.get(&key).map(|v| v.len()).unwrap_or(0);
            if in_d > 0 {
                non_zero_degrees.push(in_d);
            }
            if out_d > 0 {
                non_zero_degrees.push(out_d);
            }
        }
        non_zero_degrees.sort_unstable();
        let median_deg = if non_zero_degrees.is_empty() {
            2
        } else {
            non_zero_degrees[non_zero_degrees.len() / 2]
        };
        let t_high = median_deg.max(2);
        let t_low = t_high.div_ceil(2).max(2);
        report.t_high = t_high;
        report.t_low = t_low;

        // คำนวณ Coupling Score percentiles (P25, P75) จาก score > 0
        let mut positive_scores: Vec<usize> = func_defs
            .iter()
            .filter_map(|def| {
                let key = (def.file.clone(), def.line);
                let in_d = in_callers_set.get(&key).map(|s| s.len()).unwrap_or(0);
                let out_d = out_callees_map.get(&key).map(|v| v.len()).unwrap_or(0);
                let score = in_d * out_d;
                if score > 0 { Some(score) } else { None }
            })
            .collect();
        positive_scores.sort_unstable();
        let (p25, p75) = if positive_scores.is_empty() {
            (1, 2)
        } else {
            let idx25 = (positive_scores.len() - 1) * 25 / 100;
            let idx75 = (positive_scores.len() - 1) * 75 / 100;
            (positive_scores[idx25], positive_scores[idx75])
        };

        // ตรวจจับ Cycle (ฟังก์ชันที่สามารถเรียกวนกลับมาหาตัวเองได้ใน Call Graph)
        let cyclic_funcs: HashSet<NodeKey> = func_defs
            .iter()
            .map(|def| (def.file.clone(), def.line))
            .filter(|key| Self::can_reach_self(key, &out_callees_map))
            .collect();

        // คำนวณระดับ Level จากจุดเริ่มต้น (Level 1) ด้วย BFS
        let mut levels: HashMap<NodeKey, usize> = HashMap::new();
        let mut queue: std::collections::VecDeque<(NodeKey, usize)> = std::collections::VecDeque::new();

        for def in &func_defs {
            let key = (def.file.clone(), def.line);
            if in_callers_set.get(&key).map(|s| s.len()).unwrap_or(0) == 0 {
                levels.insert(key.clone(), 1);
                queue.push_back((key, 1));
            }
        }

        while let Some((curr_key, curr_level)) = queue.pop_front() {
            if let Some(callees) = out_callees_map.get(&curr_key) {
                for callee_key in callees {
                    let next_level = curr_level + 1;
                    let existing_level = levels.get(callee_key).copied().unwrap_or(0);
                    // ป้องกัน Infinite Loop ในกรณี Recursive / Cyclic
                    if next_level > existing_level && next_level <= 15 {
                        levels.insert(callee_key.clone(), next_level);
                        queue.push_back((callee_key.clone(), next_level));
                    }
                }
            }
        }

        // จัดหมวดหมู่ฟังก์ชัน (Role + Coupling Heat)
        for def in func_defs {
            let key = (def.file.clone(), def.line);
            let in_deg = in_callers_set.get(&key).map(|s| s.len()).unwrap_or(0);
            let callee_keys = out_callees_map.get(&key).cloned().unwrap_or_default();
            let out_deg = callee_keys.len();
            let callees: Vec<String> = callee_keys
                .iter()
                .filter_map(|ck| func_map.get(ck).map(|d| d.qualified_name()))
                .collect();
            let level = levels.get(&key).copied().unwrap_or(1);
            let callers = callers_info_map.get(&key).cloned().unwrap_or_default();
            let is_cyclic = cyclic_funcs.contains(&key);

            let role = Self::classify_role(in_deg, out_deg, t_high, t_low);
            let coupling_score = in_deg * out_deg;
            let heat = Self::classify_heat(in_deg, out_deg, coupling_score, p25, p75);

            let tier_info = FunctionTierInfo {
                def: (*def).clone(),
                level,
                callers_count: in_deg,
                callees_count: out_deg,
                role,
                coupling_score,
                heat,
                is_cyclic,
                callees,
                callee_keys,
                callers,
            };

            match role {
                FunctionRole::Isolated => report.isolated.push(tier_info),
                FunctionRole::EntryPoint => report.entry_points.push(tier_info),
                FunctionRole::Leaf => report.leaves.push(tier_info),
                FunctionRole::Hub => {
                    report.hubs.push(tier_info.clone());
                    report.intermediate.push(tier_info);
                }
                FunctionRole::Dispatcher => {
                    report.dispatchers.push(tier_info.clone());
                    report.intermediate.push(tier_info);
                }
                FunctionRole::Utility => {
                    report.utilities.push(tier_info.clone());
                    report.intermediate.push(tier_info);
                }
                FunctionRole::Bridge => {
                    report.bridges.push(tier_info.clone());
                    report.intermediate.push(tier_info);
                }
            }
        }

        // เรียงลำดับตาม Coupling Score (มาก -> น้อย) และ Level/ชื่อ
        let sort_by_impact = |a: &FunctionTierInfo, b: &FunctionTierInfo| {
            b.coupling_score
                .cmp(&a.coupling_score)
                .then(a.level.cmp(&b.level))
                .then(a.def.name.cmp(&b.def.name))
        };

        report.entry_points.sort_by(|a, b| b.callees_count.cmp(&a.callees_count).then(a.def.name.cmp(&b.def.name)));
        report.hubs.sort_by(sort_by_impact);
        report.dispatchers.sort_by(sort_by_impact);
        report.utilities.sort_by(sort_by_impact);
        report.bridges.sort_by(sort_by_impact);
        report.intermediate.sort_by(|a, b| a.level.cmp(&b.level).then(a.def.name.cmp(&b.def.name)));
        report.leaves.sort_by(|a, b| b.callers_count.cmp(&a.callers_count).then(a.def.name.cmp(&b.def.name)));
        report.isolated.sort_by_key(|t| t.def.name.clone());

        report
    }

    fn classify_role(in_deg: usize, out_deg: usize, t_high: usize, t_low: usize) -> FunctionRole {
        if in_deg == 0 && out_deg == 0 {
            FunctionRole::Isolated
        } else if in_deg == 0 {
            FunctionRole::EntryPoint
        } else if out_deg == 0 {
            FunctionRole::Leaf
        } else if in_deg >= t_high && out_deg >= t_high {
            FunctionRole::Hub
        } else if in_deg < t_low && out_deg >= t_high {
            FunctionRole::Dispatcher
        } else if in_deg >= t_high && out_deg < t_low {
            FunctionRole::Utility
        } else {
            FunctionRole::Bridge
        }
    }

    fn classify_heat(
        in_deg: usize,
        out_deg: usize,
        score: usize,
        p25: usize,
        p75: usize,
    ) -> CouplingHeat {
        if in_deg == 0 && out_deg == 0 {
            CouplingHeat::Isolated
        } else if score == 0 || (score < p25 && p75 > p25) {
            CouplingHeat::Simple
        } else if score >= p75 && p75 > 1 {
            CouplingHeat::Critical
        } else if score >= p25 {
            CouplingHeat::Important
        } else {
            CouplingHeat::Simple
        }
    }

    fn can_reach_self(
        start: &(PathBuf, usize),
        out_callees: &HashMap<(PathBuf, usize), Vec<(PathBuf, usize)>>,
    ) -> bool {
        let mut visited = HashSet::new();
        let mut stack = Vec::new();
        if let Some(neighbors) = out_callees.get(start) {
            for n in neighbors {
                stack.push(n);
            }
        }
        while let Some(curr) = stack.pop() {
            if curr == start {
                return true;
            }
            if visited.insert(curr) {
                if let Some(neighbors) = out_callees.get(curr) {
                    for n in neighbors {
                        stack.push(n);
                    }
                }
            }
        }
        false
    }
}

/// บทบาทของฟังก์ชันในสถาปัตยกรรม (Approach 1: Role + Centrality)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionRole {
    EntryPoint,
    Hub,
    Dispatcher,
    Utility,
    Bridge,
    Leaf,
    Isolated,
}

impl FunctionRole {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "entry" | "entrypoint" | "entry_point" => Some(Self::EntryPoint),
            "hub" | "hubs" => Some(Self::Hub),
            "dispatcher" | "dispatchers" => Some(Self::Dispatcher),
            "utility" | "utilities" => Some(Self::Utility),
            "bridge" | "bridges" => Some(Self::Bridge),
            "leaf" | "leaves" => Some(Self::Leaf),
            "isolated" => Some(Self::Isolated),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::EntryPoint => "EntryPoint",
            Self::Hub => "Hub",
            Self::Dispatcher => "Dispatcher",
            Self::Utility => "Utility",
            Self::Bridge => "Bridge",
            Self::Leaf => "Leaf",
            Self::Isolated => "Isolated",
        }
    }
}

/// ระดับความเสี่ยงจากการผูกมัด (Approach 3: Coupling Heat Map)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CouplingHeat {
    Isolated,
    Simple,
    Important,
    Critical,
}

/// ข้อมูลการจัดระดับของแต่ละฟังก์ชัน
#[derive(Debug, Clone)]
pub struct FunctionTierInfo {
    pub def: SymbolDef,
    pub level: usize,
    pub callers_count: usize,
    pub callees_count: usize,
    #[allow(dead_code)]
    pub role: FunctionRole,
    pub coupling_score: usize,
    pub heat: CouplingHeat,
    pub is_cyclic: bool,
    pub callees: Vec<String>,
    pub callee_keys: Vec<(PathBuf, usize)>,
    pub callers: Vec<CallerInfo>,
}

/// สรุปภาพรวมลำดับชั้นการอ่านโค้ด
#[derive(Debug, Clone, Default)]
pub struct HierarchyReport {
    pub t_high: usize,
    pub t_low: usize,
    /// จุดเริ่มต้น (In-Degree = 0 และมีไปเรียกคนอื่น)
    pub entry_points: Vec<FunctionTierInfo>,
    /// ฟังก์ชันใจกลาง (Fan-in >= T_high และ Fan-out >= T_high)
    pub hubs: Vec<FunctionTierInfo>,
    /// ตัวกระจายงาน (Fan-in < T_low และ Fan-out >= T_high)
    pub dispatchers: Vec<FunctionTierInfo>,
    /// ฟังก์ชันใช้ร่วมกัน (Fan-in >= T_high และ Fan-out < T_low)
    pub utilities: Vec<FunctionTierInfo>,
    /// ตัวเชื่อมตรงกลางทั่วไป
    pub bridges: Vec<FunctionTierInfo>,
    /// จุดประสานงานตรงกลางทั้งหมด (รวม Hubs, Dispatchers, Utilities, Bridges)
    #[allow(dead_code)]
    pub intermediate: Vec<FunctionTierInfo>,
    /// จุดฐานราก (Out-Degree = 0 มีคนเรียกแต่ไม่เรียกใครต่อ)
    pub leaves: Vec<FunctionTierInfo>,
    /// ฟังก์ชันอิสระ (ไม่มีใครเรียก และไม่เรียกใคร)
    pub isolated: Vec<FunctionTierInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_def(name: &str, scope: Option<&str>, file: &str, line: usize) -> SymbolDef {
        SymbolDef {
            name: name.to_string(),
            kind: if scope.is_some() {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            },
            file: PathBuf::from(file),
            line,
            scope: scope.map(str::to_string),
        }
    }

    #[test]
    fn same_name_methods_in_different_scopes_do_not_collide() {
        let mut graph = ProjectGraph::default();
        graph.add_file_analysis(FileAnalysis {
            file_path: PathBuf::from("a.rs"),
            language: "Rust",
            definitions: vec![
                make_def("init", Some("Alpha"), "a.rs", 2),
                make_def("helper_a", None, "a.rs", 5),
            ],
            references: vec![SymbolRef {
                target_name: "helper_a".to_string(),
                kind: SymbolKind::Function,
                file: PathBuf::from("a.rs"),
                line: 3,
                caller_name: Some("init".to_string()),
                caller_scope: Some("Alpha".to_string()),
                qualifier: None,
                call_style: CallStyle::Direct,
            }],
        });
        graph.add_file_analysis(FileAnalysis {
            file_path: PathBuf::from("b.rs"),
            language: "Rust",
            definitions: vec![make_def("init", Some("Beta"), "b.rs", 2)],
            references: vec![],
        });

        let report = graph.compute_hierarchy();
        assert_eq!(report.entry_points.len(), 1);
        assert_eq!(report.entry_points[0].def.qualified_name(), "Alpha.init");
        assert_eq!(report.entry_points[0].callees_count, 1);

        assert_eq!(report.isolated.len(), 1);
        assert_eq!(report.isolated[0].def.qualified_name(), "Beta.init");
        assert_eq!(report.isolated[0].callees_count, 0);

        // ทดสอบ find_definitions แบบ Qualified Name
        let alpha_defs = graph.find_definitions("Alpha.init");
        assert_eq!(alpha_defs.len(), 1);
        assert_eq!(alpha_defs[0].scope.as_deref(), Some("Alpha"));

        let all_init = graph.find_definitions("init");
        assert_eq!(all_init.len(), 2);
    }

    #[test]
    fn variables_never_shadow_methods_and_external_scoped_calls_stay_unresolved() {
        let mut graph = ProjectGraph::default();
        graph.add_file_analysis(FileAnalysis {
            file_path: PathBuf::from("role.rs"),
            language: "Rust",
            definitions: vec![
                make_def("label", Some("Role"), "role.rs", 5),
                make_def("parse", Some("MyParser"), "role.rs", 10),
            ],
            references: vec![],
        });
        graph.add_file_analysis(FileAnalysis {
            file_path: PathBuf::from("printer.rs"),
            language: "Rust",
            definitions: vec![
                SymbolDef {
                    name: "label".to_string(),
                    kind: SymbolKind::Variable,
                    file: PathBuf::from("printer.rs"),
                    line: 3,
                    scope: Some("Printer".to_string()),
                },
                make_def("render", Some("Printer"), "printer.rs", 2),
            ],
            references: vec![
                SymbolRef {
                    target_name: "label".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("printer.rs"),
                    line: 4,
                    caller_name: Some("render".to_string()),
                    caller_scope: Some("Printer".to_string()),
                    qualifier: Some("role".to_string()),
                    call_style: CallStyle::Method,
                },
                SymbolRef {
                    target_name: "parse".to_string(),
                    kind: SymbolKind::Function,
                    file: PathBuf::from("printer.rs"),
                    line: 5,
                    caller_name: Some("render".to_string()),
                    caller_scope: Some("Printer".to_string()),
                    qualifier: Some("Cli".to_string()),
                    call_style: CallStyle::ScopedPath,
                },
            ],
        });

        let callees = graph.find_callees("Printer.render");
        assert_eq!(callees.len(), 2);
        let label_callee = callees.iter().find(|c| c.target_name == "label").unwrap();
        assert_eq!(
            label_callee.resolved_def.as_ref().map(|d| d.qualified_name()),
            Some("Role.label".to_string())
        );

        let parse_callee = callees.iter().find(|c| c.target_name == "parse").unwrap();
        assert!(parse_callee.resolved_def.is_none());
    }

    #[test]
    fn scan_with_excludes_skips_matching_paths() {
        let graph = ProjectGraph::scan_with_excludes(
            Path::new("src"),
            &["printer.rs".to_string()],
        )
        .expect("scan src should succeed");
        assert!(graph.files.iter().all(|f| !f.file_path.ends_with("printer.rs")));
    }
}
