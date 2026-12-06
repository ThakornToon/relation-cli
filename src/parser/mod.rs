pub mod c_family;
pub mod tokenizer;

use std::fs;
use std::path::Path;

use c_family::{Language, UniversalCStyleParser};
use crate::model::FileAnalysis;

/// ตรวจสอบประเภทไฟล์จากนามสกุล (.rs, .java, .cpp, .c, .h, .hpp) แล้ว Parse อัตโนมัติ
pub fn parse_file(path: &Path) -> Result<Option<FileAnalysis>, String> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_lowercase();

    let lang = match extension.as_str() {
        "rs" => Language::Rust,
        "java" => Language::Java,
        "cpp" | "cc" | "cxx" | "hpp" => Language::Cpp,
        "c" | "h" => Language::C,
        _ => return Ok(None), // ข้ามไฟล์ที่ไม่รองรับ
    };

    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => return Err(format!("ไม่สามารถอ่านไฟล์ {path:?}: {e}")),
    };

    let analysis = UniversalCStyleParser::parse(path, &content, lang);
    Ok(Some(analysis))
}
