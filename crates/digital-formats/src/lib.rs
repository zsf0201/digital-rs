//! digital-formats: `.dig` / XStream XML handling and element library scanning.

pub mod dig;
pub mod importer;
pub mod library;
pub mod png_export;
pub mod table_export;
pub mod xml;
pub mod zip_export;

pub use dig::{CircuitData, DigElement, DigFile, DigWire, TestCaseElement};
pub use importer::{
    ByteArray, ByteArrayFromValueArray, DataField, DataFieldValueArray, FileLocator, ImportError,
    MultiValueArray, ValueArray, load_program_memory_file, read_file, read_file_into,
};
pub use library::Library;
pub use png_export::{PngExportError, render_svg_to_png, write_png};
pub use table_export::{
    Bus, BusInfo, TableExportError, ThreeState, TruthTableData, format_csv, format_csv_condensed,
    format_hex, format_latex, format_test_case, format_test_case_with_buses,
};
pub use zip_export::{ZipEntry, ZipExportError, build_zip, export_zip, export_zip_to_file};
