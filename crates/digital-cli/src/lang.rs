//! CLI localization (`--lang` / `DIGITAL_LANG`).
//!
//! English is the default and matches the original `lang_en.xml` strings
//! byte for byte. Chinese strings come from `lang_zh.xml`; keys missing in
//! the Chinese bundle fall back to English, matching the original loader.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
}

impl Lang {
    /// Parses a language code (`en`, `zh`, `zh-CN`, `zh_CN`, ...).
    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.trim().to_ascii_lowercase();
        let primary = lower.split(['-', '_']).next().unwrap_or("");
        match primary {
            "en" => Some(Lang::En),
            "zh" => Some(Lang::Zh),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    /// Returns the localized string for `key` (English fallback).
    pub fn get(self, key: &str) -> &'static str {
        for (k, en, zh) in STRINGS {
            if *k == key {
                return match self {
                    Lang::En => en,
                    Lang::Zh if !zh.is_empty() => zh,
                    Lang::Zh => en,
                };
            }
        }
        ""
    }

    /// Replaces `{0}`, `{1}`, ... placeholders in the localized string.
    pub fn format(self, key: &str, args: &[&str]) -> String {
        let mut s = self.get(key).to_string();
        for (i, arg) in args.iter().enumerate() {
            s = s.replace(&format!("{{{i}}}"), arg);
        }
        s
    }
}

const STRINGS: &[(&str, &str, &str)] = &[
    (
        "cli_nonOptionalArgumentMissing_N",
        "The non-optional argument {0} is missing.",
        "缺少非可选参数 {0}",
    ),
    (
        "cli_notABool_N",
        "The value {0} is not a boolean.",
        "{0} 不是布尔类型",
    ),
    (
        "cli_notANumber_N",
        "The value {0} is not a number.",
        "{0} 不是数字",
    ),
    (
        "cli_noArgument_N_available",
        "The argument {0} is not defined.",
        "参数 {0} 未定义",
    ),
    (
        "cli_notEnoughArgumentsGiven",
        "There are not enough arguments.",
        "缺少参数",
    ),
    (
        "cli_toMuchArguments",
        "There are too many arguments.",
        "太多参数",
    ),
    ("cli_invalidType_N", "Invalid type.", "无效类型"),
    (
        "cli_command_N_hasNoSubCommand_N",
        "The command {0} has no sub-command {1}.",
        "{0} 没有子命令 {1}",
    ),
    ("cli_options", "Options:", "选项"),
    (
        "cli_help_test",
        "The first file name specifies the circuit to be tested.\n        If a second file name is specified, the test cases are executed from this file.\n        If no second file name is specified, the tests are executed from the first file.\n    ",
        "第一个文件名指定将要被测的电路。如果指定第二个文件名，则执行该文件中的测试用例。",
    ),
    (
        "cli_help_test_circ",
        "Name of the file to be tested.",
        "待测文件的文件名",
    ),
    (
        "cli_help_test_tests",
        "Name of a file with test cases.",
        "测试用例文件的文件名",
    ),
    (
        "cli_help_test_allowMissingInputs",
        "Allows the lack of inputs in the circuit which are\n        defined in the test case. This can be useful if there are several possible solutions which may\n        depend on different inputs.\n    ",
        "允许电路中缺少测试用例中定义的输入。 如果有几种可能的解决方案可能取决于不同的输入，这将很有用。",
    ),
    (
        "cli_help_test_verbose",
        "If set, the value table is output in case of an error.",
        "如果设置，当发生错误时，输出相关值的表格。",
    ),
    ("cli_thereAreTestFailures", "Tests have failed.", "测试失败"),
    (
        "cli_errorExecutingTests",
        "An error has occurred during the execution of the tests.",
        "执行测试时发生错误",
    ),
    (
        "cli_help_svg",
        "Can be used to create an SVG file from a circuit.",
        "根据电路创建 SVG 文件",
    ),
    (
        "cli_help_svg_dig",
        "The file name of the circuit.",
        "电路文件名",
    ),
    (
        "cli_help_svg_svg",
        "The name of the SVG file to be written.",
        "SVG 文件名",
    ),
    (
        "cli_help_svg_ieee",
        "Use the IEEE symbols.",
        "使用 IEEE 符号",
    ),
    (
        "cli_help_svg_LaTeX",
        "Text is inserted in LaTeX notation. Inkscape is required for further processing.",
        "",
    ),
    (
        "cli_help_svg_pinsInMathMode",
        "For pin labels, use math mode even if no indexes are contained.",
        "",
    ),
    (
        "cli_help_svg_hideTest",
        "The test cases are not exported.",
        "",
    ),
    (
        "cli_help_svg_noShapeFilling",
        "Polygons are not filled.",
        "",
    ),
    (
        "cli_help_svg_smallIO",
        "Inputs and outputs are represented as small circles.",
        "",
    ),
    (
        "cli_help_svg_noPinMarker",
        "The blue and red pin markers on the symbols are omitted.",
        "",
    ),
    (
        "cli_help_svg_thinnerLines",
        "If set, the lines are drawn slightly thinner.",
        "",
    ),
    (
        "cli_help_svg_highContrast",
        "The wires and the text of the pins are displayed in black.",
        "",
    ),
    ("cli_help_svg_monochrome", "Only gray colors are used.", ""),
    (
        "cli_errorCreatingSVG",
        "Error while creating the SVG file!",
        "创建 SVG 文件遇到错误！",
    ),
    (
        "cli_help_stats",
        "Creates a CSV file which contains the circuit statistics.\n        All components used are listed in the CSV file.\n    ",
        "创建包含电路统计信息的 CSV 文件。",
    ),
    (
        "cli_help_stats_dig",
        "File name of the circuit.",
        "电路文件名",
    ),
    (
        "cli_help_stats_csv",
        "Name of the CSV file to be created.\n        If this option is missing, the table is written to stdout.\n    ",
        "CSV 文件名，如果为空，将写入到标准输出。",
    ),
    (
        "cli_errorCreatingStats",
        "Error while creating the stats file!",
        "创建统计文件时遇到错误！",
    ),
    ("cli_run_noClock", "No running clock found in circuit!", ""),
    ("cli_errorRunningCircuit", "Error running the circuit!", ""),
    ("cli_help_run", "Runs a circuit headless.", ""),
    ("cli_help_run_dig", "File name of the circuit.", ""),
    (
        "err_moreThanOneFastClock",
        "Only one clock component with high frequency is allowed.",
        "仅允许存在一个高频时钟组件。",
    ),
    (
        "err_circuitContainsNoComponents",
        "The circuit contains no components!",
        "电路没有任何组件！",
    ),
    (
        "err_errorWritingFile_N",
        "Error writing file {0}.",
        "写文件 {0} 时发生错误。",
    ),
    (
        "err_invalidFileFormat",
        "Invalid file format",
        "文件格式无效",
    ),
    (
        "err_tableHasToManyResultColumns",
        "The table has too many columns!",
        "表中包含太多列！",
    ),
    (
        "err_errorExportingZip",
        "Error writing the ZIP file.",
        "创建压缩 zip 时遇到错误。",
    ),
    (
        "err_noRomFound",
        "No program memory found! The program memory needs to be flagged as such.",
        "未发现程序存储器！",
    ),
    (
        "err_errorLoadingRomData",
        "Error loading the program memory.",
        "加载编程数据时出错。",
    ),
    (
        "err_ProgMemLabelsNotDifferent",
        "If programs are to be loaded into several RAMs, all RAMs must have\n        different names. The lexical order then determines the order of the RAMs.",
        "如果要将程序加载到多个RAM中，则所有RAM必须具有不同的名称。",
    ),
    (
        "err_allMemoriesNeedToHaveTheSameByteWidth",
        "All memories into which data are to be loaded require the same bit width.",
        "所有待加载数据必须具有相同的位宽",
    ),
    ("err_noTestData", "No test data found.", "未发现测试数据。"),
    ("msg_testPassed_N", "{0} test rows passed", "{0} 测试行通过"),
    ("msg_test_N_Failed", "{0} failed", "{0} 失败"),
    (
        "msg_errorCreatingModel",
        "Error creating the circuit",
        "新建电路时遇到错误",
    ),
    (
        "cli_invalidJobs",
        "Invalid value for --jobs: {0}",
        "--jobs 的值无效：{0}",
    ),
    (
        "cli_invalidTimeout",
        "Invalid value for --timeout: {0}",
        "--timeout 的值无效：{0}",
    ),
    (
        "cli_invalidReport",
        "Invalid value for --report: {0}",
        "--report 的值无效：{0}",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code("EN-us"), Some(Lang::En));
        assert_eq!(Lang::from_code("zh"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("zh_CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("de"), None);
        assert_eq!(Lang::from_code(""), None);
    }

    #[test]
    fn english_and_chinese_strings() {
        assert_eq!(
            Lang::En.format("cli_noArgument_N_available", &["foo"]),
            "The argument foo is not defined."
        );
        assert_eq!(
            Lang::Zh.format("cli_noArgument_N_available", &["foo"]),
            "参数 foo 未定义"
        );
        // Missing zh keys fall back to English.
        assert_eq!(
            Lang::Zh.get("cli_run_noClock"),
            "No running clock found in circuit!"
        );
        assert_eq!(Lang::Zh.get("cli_options"), "选项");
    }
}
