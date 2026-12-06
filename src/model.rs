use std::path::PathBuf;

/// ประเภทของ Symbol ที่เราตรวจจับ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Method,
    Variable,
}

impl SymbolKind {
    pub fn badge(&self) -> &'static str {
        match self {
            SymbolKind::Function => "fn",
            SymbolKind::Method => "method",
            SymbolKind::Variable => "var",
        }
    }
}

/// การประกาศ (Definition) ของ Symbol ในโค้ด
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SymbolDef {
    /// ชื่อฟังก์ชัน หรือ ตัวแปร
    pub name: String,
    /// ชนิดของ Symbol (Function / Method / Variable)
    pub kind: SymbolKind,
    /// ไฟล์ที่พบ
    pub file: PathBuf,
    /// บรรทัดที่นิยาม (1-based)
    pub line: usize,
    /// Scope พ่อ เช่น ชื่อ Class หรือ None หากอยู่ระดับบนสุด (Top-level)
    pub scope: Option<String>,
}

impl SymbolDef {
    pub fn qualified_name(&self) -> String {
        match &self.scope {
            Some(s) => format!("{s}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

/// รูปแบบการเรียกใช้งาน Symbol
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CallStyle {
    /// เรียกตรง เช่น foo()
    #[default]
    Direct,
    /// เรียกผ่าน instance เช่น obj.foo() หรือ ptr->foo()
    Method,
    /// เรียกผ่าน scope/module path เช่น Type::foo() หรือ mod::foo()
    ScopedPath,
}

/// การเรียกใช้งาน (Reference / Call)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolRef {
    /// ชื่อ Symbol ที่ถูกเรียก
    pub target_name: String,
    /// ชนิดของการอ้างอิง
    pub kind: SymbolKind,
    /// ไฟล์ที่เกิดการเรียก
    pub file: PathBuf,
    /// บรรทัดที่เกิดการเรียก (1-based)
    pub line: usize,
    /// ฟังก์ชันที่เป็นผู้เรียก (Caller) ถ้าถูกเรียกที่ระดับ Module/Global จะเป็น None
    pub caller_name: Option<String>,
    /// Scope ของผู้เรียก (เช่น ชื่อ Class/Struct)
    pub caller_scope: Option<String>,
    /// ชื่อตัวนำหน้า/ขอบเขตของการเรียก (เช่น "Cli", "self", "ProjectGraph")
    pub qualifier: Option<String>,
    /// ลักษณะการเรียก (Direct / Method / ScopedPath)
    pub call_style: CallStyle,
}

/// ข้อมูลการวิเคราะห์ของ 1 ไฟล์
#[allow(dead_code)]
#[derive(Debug, Default, Clone)]
pub struct FileAnalysis {
    pub file_path: PathBuf,
    pub language: &'static str,
    pub definitions: Vec<SymbolDef>,
    pub references: Vec<SymbolRef>,
}
