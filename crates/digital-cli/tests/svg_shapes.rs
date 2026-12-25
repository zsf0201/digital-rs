//! SVG shape parity tests for the long-tail elements (Seven-Seg, LED,
//! LightBulb, diodes, FETs, Delay, Driver, Fuse, Break, Reset, TransGate,
//! Data, DIL/LAYOUT/CUSTOM subcircuits, Const formats and multilingual text).

use digital_cli::{SvgOptions, export_svg_file};
use digital_formats::{DigFile, Library};
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "digital_rs_svg_shapes_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn circuit(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<circuit><version>1</version><attributes/><visualElements>{body}</visualElements><wires/></circuit>\n"
    )
}

fn write_file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

fn svg_of(dir: &Path, name: &str, body: &str) -> String {
    let src = write_file(dir, name, &circuit(body));
    let data = DigFile::read(&src).unwrap().circuit();
    let lib = Library::scan(dir);
    let out = dir.join(format!("{name}.svg"));
    export_svg_file(&data, &lib, &SvgOptions::default(), &out).unwrap();
    std::fs::read_to_string(&out).unwrap()
}

fn svg_with_opts(dir: &Path, name: &str, body: &str, opts: &SvgOptions) -> String {
    let src = write_file(dir, name, &circuit(body));
    let data = DigFile::read(&src).unwrap().circuit();
    let lib = Library::scan(dir);
    let out = dir.join(format!("{name}.svg"));
    export_svg_file(&data, &lib, opts, &out).unwrap();
    std::fs::read_to_string(&out).unwrap()
}

#[test]
fn seven_seg_and_hex_shapes() {
    let dir = temp_dir("seven");
    let svg = svg_of(
        &dir,
        "seven.dig",
        r##"<visualElement><elementName>Seven-Seg</elementName><elementAttributes><entry><string>commonCathode</string><boolean>true</boolean></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Seven-Seg-Hex</elementName><elementAttributes/><pos x="200" y="0"/></visualElement>"##,
    );
    assert!(
        svg.contains(r##"<path d="M -10,1 L 70,1 L 70,139 L -10,139 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##),
        "{svg}"
    );
    assert!(
        svg.contains(r##"<path d="M 12.04,5 L 52.8,5 L 58.15,10.61 L 52.28,16.22 L 11.52,16.22 L 6.17,10.61 Z" stroke="#ff0000" stroke-width="0.0" fill="#ff0000" fill-opacity="1.0"/>"##),
        "{svg}"
    );
    assert!(svg.contains(r##"<circle cx="62.0" cy="131.0" r="4.0" stroke="#ff0000" stroke-width="0.0" fill="#ff0000" />"##));
    assert!(svg.contains(
        r##"<path d="M 70,139 L 80,139" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<path d="M 190,1 L 270,1 L 270,139 L 190,139 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn led_light_bulb_and_io_pin_numbers() {
    let dir = temp_dir("led");
    let svg = svg_of(
        &dir,
        "led.dig",
        r##"<visualElement><elementName>LED</elementName><elementAttributes><entry><string>Label</string><string>L1</string></entry></elementAttributes><pos x="0" y="200"/></visualElement>
<visualElement><elementName>LED</elementName><elementAttributes><entry><string>Label</string><string>L0</string></entry><entry><string>Size</string><int>0</int></entry></elementAttributes><pos x="0" y="260"/></visualElement>
<visualElement><elementName>LightBulb</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="0" y="320"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Q</string></entry><entry><string>pinNumber</string><string>7</string></entry></elementAttributes><pos x="100" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>D</string></entry><entry><string>pinNumber</string><string>3</string></entry></elementAttributes><pos x="100" y="60"/></visualElement>"##,
    );
    assert!(svg.contains(r##"<circle cx="16.0" cy="200.0" r="15.0" stroke="#000000" stroke-width="4.0" fill="#000000" />"##));
    assert!(svg.contains(r##"<circle cx="16.0" cy="200.0" r="13.0" stroke="#ff0000" stroke-width="0.0" fill="#ff0000" />"##));
    assert!(svg.contains(r##"<text text-anchor="start" x="45.0" y="209.0" fill="#000000" style="font-size:24px">L1</text>"##));
    assert!(svg.contains(r##"<circle cx="11.0" cy="260.0" r="10.0" stroke="#000000" stroke-width="4.0" fill="#000000" />"##));
    assert!(svg.contains(r##"<circle cx="11.0" cy="260.0" r="8.0" stroke="#ff0000" stroke-width="0.0" fill="#ff0000" />"##));
    assert!(svg.contains(
        r##"<path d="M -11,329 L 11,351" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(
        r##"<path d="M -11,351 L 11,329" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<circle cx="0.0" cy="340.0" r="18.0" stroke="#000000" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(">Q (7)</tspan>"));
    assert!(svg.contains(">D (3)</tspan>"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diodes_and_fets() {
    let dir = temp_dir("fet");
    let svg = svg_of(
        &dir,
        "fet.dig",
        r##"<visualElement><elementName>DiodeBackward</elementName><elementAttributes/><pos x="0" y="400"/></visualElement>
<visualElement><elementName>DiodeForward</elementName><elementAttributes><entry><string>Blown</string><boolean>true</boolean></entry></elementAttributes><pos x="60" y="400"/></visualElement>
<visualElement><elementName>NFET</elementName><elementAttributes><entry><string>Label</string><string>N</string></entry></elementAttributes><pos x="0" y="480"/></visualElement>
<visualElement><elementName>PFET</elementName><elementAttributes/><pos x="60" y="480"/></visualElement>
<visualElement><elementName>FGNFET</elementName><elementAttributes><entry><string>Blown</string><boolean>true</boolean></entry></elementAttributes><pos x="120" y="480"/></visualElement>
<visualElement><elementName>FGPFET</elementName><elementAttributes/><pos x="180" y="480"/></visualElement>"##,
    );
    assert!(svg.contains(r##"<path d="M -10,381 L 10,381 L 0,399 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 50,401 L 70,401 L 60,419 Z" stroke-dasharray="4.0,4.0" stroke="#000000" stroke-width="1.0" fill="none"/>"##));
    assert!(svg.contains(
        r##"<path d="M 20,480 L 8,480 L 8,485" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<path d="M 12,500 L 17,498 L 17,502 Z" stroke="#000000" stroke-width="2.0" fill="#000000" fill-opacity="1.0"/>"##));
    assert!(svg.contains(r##"<path d="M 80,480 L 68,480 L 68,485" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 79,500 L 74,498 L 74,502 Z" stroke="#000000" stroke-width="2.0" fill="#000000" fill-opacity="1.0"/>"##));
    assert!(svg.contains(
        r##"<path d="M 126,516 L 126,484" stroke="#ff0000" stroke-width="6.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<path d="M 135,500 L 140,498 L 140,502 Z" stroke="#000000" stroke-width="2.0" fill="#000000" fill-opacity="1.0"/>"##));
    assert!(svg.contains(r##"<path d="M 202,500 L 197,498 L 197,502 Z" stroke="#000000" stroke-width="2.0" fill="#000000" fill-opacity="1.0"/>"##));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delay_driver_fuse_break_reset_transgate_data() {
    let dir = temp_dir("misc");
    let svg = svg_of(
        &dir,
        "misc.dig",
        r##"<visualElement><elementName>Delay</elementName><elementAttributes/><pos x="0" y="560"/></visualElement>
<visualElement><elementName>Driver</elementName><elementAttributes><entry><string>flipSelPos</string><boolean>true</boolean></entry><entry><string>invertDriverOutput</string><boolean>true</boolean></entry></elementAttributes><pos x="0" y="620"/></visualElement>
<visualElement><elementName>DriverInvSel</elementName><elementAttributes/><pos x="60" y="620"/></visualElement>
<visualElement><elementName>Fuse</elementName><elementAttributes/><pos x="0" y="700"/></visualElement>
<visualElement><elementName>Fuse</elementName><elementAttributes><entry><string>Blown</string><boolean>true</boolean></entry></elementAttributes><pos x="60" y="700"/></visualElement>
<visualElement><elementName>Break</elementName><elementAttributes><entry><string>Label</string><string>BR</string></entry><entry><string>enabled</string><boolean>false</boolean></entry></elementAttributes><pos x="0" y="760"/></visualElement>
<visualElement><elementName>Reset</elementName><elementAttributes><entry><string>Label</string><string>RST</string></entry></elementAttributes><pos x="0" y="820"/></visualElement>
<visualElement><elementName>TransGate</elementName><elementAttributes/><pos x="0" y="900"/></visualElement>
<visualElement><elementName>Data</elementName><elementAttributes/><pos x="0" y="960"/></visualElement>"##,
    );
    assert!(svg.contains(r##"<path d="M 1,550 L 39,550 L 39,570 L 1,570 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(
        r##"<path d="M 10,560 L 30,560" stroke="#000000" stroke-width="2.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<path d="M -19,608 L 19,620 L -19,632 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(
        r##"<path d="M 0,640 L 0,627" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<circle cx="27.0" cy="620.0" r="6.0" stroke="#000000" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(
        r##"<path d="M 33,620 L 40,620" stroke="#000000" stroke-width="4.0" fill="none"/>"##
    ));
    assert!(svg.contains(r##"<circle cx="60.0" cy="606.0" r="6.0" stroke="#000000" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(r##"<path d="M 0,700 C 0,697 2,695 5,695 C 8,695 10,698 10,700 C 10,703 12,705 15,705 C 18,705 20,702 20,700" stroke="#000000" stroke-width="2.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 60,700 C 60,697 62,695 65,695" stroke="#000000" stroke-width="2.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 75,705 C 78,705 80,702 80,700" stroke="#000000" stroke-width="2.0" fill="none"/>"##));
    assert!(svg.contains(r##"<circle cx="17.0" cy="760.0" r="15.0" stroke="#c0c0c0" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(r##"<text text-anchor="start" x="45.0" y="769.0" fill="#c0c0c0" style="font-size:24px">BR</text>"##));
    assert!(svg.contains(r##"<circle cx="-10.0" cy="820.0" r="9.0" stroke="#000000" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(r##"<path d="M -51,805 L -21,805 L -21,835 L -51,835 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<text text-anchor="start" x="-47.0" y="820.5" fill="#808080" style="font-size:18px">R</text>"##));
    assert!(svg.contains(r##"<text text-anchor="end" x="-64.0" y="829.0" fill="#000000" style="font-size:24px">RST</text>"##));
    assert!(svg.contains(r##"<path d="M 0,900 L 0,880 L 40,900 L 40,880 L 0,900 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 0,900 L 0,920 L 40,900 L 40,920 L 0,900 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<circle cx="20.0" cy="915.0" r="4.0" stroke="#000000" stroke-width="4.0" fill="none" />"##));
    assert!(svg.contains(r##"<text text-anchor="end" x="30.0" y="991.0" fill="#000000" style="font-size:24px">A</text>"##));
    assert!(svg.contains(r##"<text text-anchor="end" x="30.0" y="1026.0" fill="#000000" style="font-size:24px">B</text>"##));
    assert!(svg.contains(r##"<text text-anchor="end" x="30.0" y="1061.0" fill="#000000" style="font-size:24px">C</text>"##));
    assert!(svg.contains(r##"<path d="M 32,995 L 57,995 L 82,995" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 32,1030 L 57,1030 L 57,1005 L 82,1005" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn const_formats_multilingual_and_text() {
    let dir = temp_dir("const");
    let svg = svg_of(
        &dir,
        "const.dig",
        r##"<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><int>255</int></entry><entry><string>Bits</string><int>8</int></entry><entry><string>intFormat</string><string>hex</string></entry></elementAttributes><pos x="0" y="1100"/></visualElement>
<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><int>255</int></entry><entry><string>Bits</string><int>8</int></entry><entry><string>intFormat</string><string>decSigned</string></entry></elementAttributes><pos x="0" y="1140"/></visualElement>
<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><int>65</int></entry><entry><string>Bits</string><int>8</int></entry><entry><string>intFormat</string><string>ascii</string></entry></elementAttributes><pos x="0" y="1180"/></visualElement>
<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><int>5</int></entry><entry><string>Bits</string><int>8</int></entry><entry><string>intFormat</string><string>bin</string></entry></elementAttributes><pos x="0" y="1220"/></visualElement>
<visualElement><elementName>Const</elementName><elementAttributes><entry><string>Value</string><int>255</int></entry><entry><string>Bits</string><int>8</int></entry></elementAttributes><pos x="0" y="1260"/></visualElement>
<visualElement><elementName>Rectangle</elementName><elementAttributes><entry><string>Label</string><string>{{en Hello}}{{de Hallo}}</string></entry></elementAttributes><pos x="100" y="1100"/></visualElement>
<visualElement><elementName>Text</elementName><elementAttributes><entry><string>Description</string><string>{{en Hi}}{{de Hallo}}</string></entry><entry><string>textFontSize</string><int>36</int></entry></elementAttributes><pos x="100" y="1200"/></visualElement>"##,
    );
    assert!(svg.contains(">0xFF</text>"));
    assert!(svg.contains(">-1</text>"));
    assert!(svg.contains(">'A'</text>"));
    assert!(svg.contains(">0b00000101</text>"));
    assert!(svg.contains(">FF</text>"));
    assert!(svg.contains(">Hello</text>"));
    assert!(svg.contains(r##"style="font-size:36px">Hi</text>"##));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dil_layout_and_custom_shapes() {
    let dir = temp_dir("custom");
    write_file(
        &dir,
        "chip.dig",
        r##"<?xml version="1.0" encoding="utf-8"?>
<circuit><version>1</version><attributes>
<entry><string>shapeType</string><shapeType>DIL</shapeType></entry>
<entry><string>Width</string><int>2</int></entry>
<entry><string>pinCount</string><int>4</int></entry>
</attributes><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry><entry><string>pinNumber</string><string>1</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry><entry><string>pinNumber</string><string>2</string></entry></elementAttributes><pos x="0" y="40"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>C</string></entry><entry><string>pinNumber</string><string>3</string></entry></elementAttributes><pos x="40" y="40"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>D</string></entry><entry><string>pinNumber</string><string>4</string></entry></elementAttributes><pos x="40" y="0"/></visualElement>
</visualElements><wires/></circuit>
"##,
    );
    write_file(
        &dir,
        "my_chip.dig",
        r##"<?xml version="1.0" encoding="utf-8"?>
<circuit><version>1</version><attributes>
<entry><string>shapeType</string><shapeType>DIL</shapeType></entry>
<entry><string>Width</string><int>1</int></entry>
</attributes><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>X</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="20" y="0"/></visualElement>
</visualElements><wires/></circuit>
"##,
    );
    write_file(
        &dir,
        "lay.dig",
        r##"<?xml version="1.0" encoding="utf-8"?>
<circuit><version>1</version><attributes>
<entry><string>shapeType</string><shapeType>LAYOUT</shapeType></entry>
<entry><string>Width</string><int>2</int></entry>
<entry><string>Height</string><int>2</int></entry>
<entry><string>backgroundColor</string><awt-color><red>255</red><green>255</green><blue>180</blue><alpha>200</alpha></awt-color></entry>
</attributes><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="40" y="40"/></visualElement>
</visualElements><wires/></circuit>
"##,
    );
    write_file(
        &dir,
        "cust.dig",
        r##"<?xml version="1.0" encoding="utf-8"?>
<circuit><version>1</version><attributes>
<entry><string>shapeType</string><shapeType>CUSTOM</shapeType></entry>
<entry><string>customShape</string><shape>
<pins>
<entry><string>A</string><pin><pos x="0" y="0"/><showLabel>true</showLabel></pin></entry>
<entry><string>Y</string><pin><pos x="40" y="0"/><showLabel>true</showLabel></pin></entry>
</pins>
<drawables>
<poly><poly path="M 0,-10 L 40,0 L 0,10 Z" evenOdd="false"/><thickness>4</thickness><filled>true</filled><color><red>255</red><green>255</green><blue>180</blue><alpha>200</alpha></color></poly>
<poly><poly reference="../../poly/poly"/><thickness>4</thickness><filled>false</filled><color><red>0</red><green>0</green><blue>0</blue><alpha>255</alpha></color></poly>
</drawables>
<label><p1 x="20" y="-12"/><p2 x="21" y="-12"/><text></text><orientation>CENTERBOTTOM</orientation><size>24</size><color><red>0</red><green>0</green><blue>0</blue><alpha>255</alpha></color></label>
</shape></entry>
</attributes><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="40" y="0"/></visualElement>
</visualElements><wires/></circuit>
"##,
    );
    let svg = svg_of(
        &dir,
        "top.dig",
        r##"<visualElement><elementName>chip.dig</elementName><elementAttributes><entry><string>Label</string><string>U1</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>my_chip.dig</elementName><elementAttributes/><pos x="0" y="120"/></visualElement>
<visualElement><elementName>lay.dig</elementName><elementAttributes/><pos x="200" y="0"/></visualElement>
<visualElement><elementName>cust.dig</elementName><elementAttributes><entry><string>Label</string><string>X1</string></entry></elementAttributes><pos x="100" y="200"/></visualElement>"##,
    );
    // DIL body, notches, short name and label.
    assert!(svg.contains(r##"<path d="M 10,-20 L 20,-20 C 20,-14 24,-10 30,-10 C 36,-10 40,-14 40,-20 L 50,-20 L 50,60 L 10,60 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 10,-10 L 2,-10 L 2,10 L 10,10" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(r##"<path d="M 50,-10 L 58,-10 L 58,10 L 50,10" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(">chip</text>"));
    assert!(svg.contains(">U1</text>"));
    assert!(svg.contains(">my_chip</text>"));
    // LAYOUT fill, outline, name and pin labels.
    assert!(svg.contains(r##"<path d="M 200,0 L 240,0 L 240,40 L 200,40 Z" stroke="#ffffb4" stroke-width="0.0" fill="#ffffb4" fill-opacity="0.7843137254901961"/>"##));
    assert!(svg.contains(r##"<text text-anchor="middle" x="220.0" y="57.5" fill="#808080" style="font-size:18px">lay</text>"##));
    // CUSTOM shape: both the filled polygon and the referenced outline.
    assert!(svg.contains(r##"<path d="M 100,190 L 140,200 L 100,210 Z" stroke="#ffffb4" stroke-width="4.0" fill="#ffffb4" fill-opacity="0.7843137254901961"/>"##));
    assert!(svg.contains(r##"<path d="M 100,190 L 140,200 L 100,210 Z" stroke="#000000" stroke-width="4.0" fill="none"/>"##));
    assert!(svg.contains(">X1</text>"));
    // Custom shape pin labels are drawn outputs first, then inputs.
    let y_pos = svg
        .find(r##"x="136.0" y="206.75" fill="#808080" style="font-size:18px">Y</text>"##)
        .unwrap();
    let a_pos = svg
        .find(r##"x="104.0" y="206.75" fill="#808080" style="font-size:18px">A</text>"##)
        .unwrap();
    assert!(y_pos < a_pos, "{svg}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clock_small_io_draws_wave() {
    let dir = temp_dir("clock");
    let opts = SvgOptions {
        small_io: true,
        ..Default::default()
    };
    let svg = svg_with_opts(
        &dir,
        "clk.dig",
        r##"<visualElement><elementName>Clock</elementName><elementAttributes><entry><string>Label</string><string>CLK</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>"##,
        &opts,
    );
    assert!(svg.contains(
        r##"<circle cx="-4.0" cy="0.0" r="4.0" stroke="#000000" stroke-width="4.0" fill="none" />"##
    ));
    assert!(svg.contains(r##"<path d="M -14,-10 L -9,-10 L -9,-20 L -4,-20 L -4,-10 L 1,-10 L 1,-20 L 6,-20" stroke="#000000" stroke-width="2.0" fill="none"/>"##));
    let _ = std::fs::remove_dir_all(&dir);
}
