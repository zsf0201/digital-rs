use digital_analysis::BuilderInterface;
use digital_analysis::builder::atf::{ATFDevice, TT2Exporter};
use digital_analysis::builder::cupl::{CuplExporter, Gal22v10CuplExporter};
use digital_analysis::builder::gal::{Gal16v8JedecExporter, Gal22v10JedecExporter};
use digital_analysis::builder::jedec::{FuseMap, JedecWriter};
use digital_analysis::builder::pinmap::PinMap;
use digital_analysis::expression::Expression;

fn v(name: &str) -> Expression {
    Expression::variable(name)
}

fn not(e: Expression) -> Expression {
    Expression::not(e)
}

fn and(es: Vec<Expression>) -> Expression {
    Expression::and(es).unwrap()
}

fn or(es: Vec<Expression>) -> Expression {
    Expression::or(es).unwrap()
}

#[test]
fn jedec_writer_checksum_matches_java_oracle() {
    let mut w = JedecWriter::new();
    w.println("TEST*");
    w.println("QF0384*");
    w.println("F0*  ");
    w.println("L10 101*");
    let s = w.finish_string();
    assert_eq!(s, "\u{2}TEST*\r\nQF0384*\r\nF0*  \r\nL10 101*\r\n\u{3}05C4");
}

#[test]
fn jedec_writer_fuse_map_matches_java_oracle() {
    let mut map = FuseMap::new(500);
    // FuseMapTest.createFuseMap(): first line 01001110000010001111000011111111,
    // second line 01010001000000000000000000000000.
    let line1 = "01001110000010001111000011111111";
    let line2 = "01010001000000000000000000000000";
    for (i, c) in line1.chars().enumerate() {
        if c == '1' {
            map.set_fuse(i, true);
        }
    }
    for (i, c) in line2.chars().enumerate() {
        if c == '1' {
            map.set_fuse(32 + i, true);
        }
    }
    let mut w = JedecWriter::new();
    w.println("Test*");
    w.write_fuse_map(&map);
    let s = w.finish_string();
    assert_eq!(
        s,
        "\u{2}Test*\r\nQF500*\r\nG0*\r\nF0*\r\nL0 01001110000010001111000011111111*\r\nL32 01010001000000000000000000000000*\r\nC021A*\r\n\u{3}141D"
    );
}

#[test]
fn gal16v8_jedec_sequential_matches_java_oracle() {
    let d = v("D");
    let q0 = v("Q0");
    let q1 = v("Q1");
    let q2 = v("Q2");

    let q0d = not(q0.clone());
    let q1d = or(vec![
        and(vec![not(d.clone()), not(q1.clone()), q0.clone()]),
        and(vec![not(d.clone()), q1.clone(), not(q0.clone())]),
        and(vec![d.clone(), not(q1.clone()), not(q0.clone())]),
        and(vec![d.clone(), q1.clone(), q0.clone()]),
    ]);
    let q2d = or(vec![
        and(vec![
            not(d.clone()),
            not(q2.clone()),
            q1.clone(),
            q0.clone(),
        ]),
        and(vec![not(d.clone()), q2.clone(), not(q1.clone())]),
        and(vec![q2.clone(), q1.clone(), not(q0.clone())]),
        and(vec![
            d.clone(),
            not(q2.clone()),
            not(q1.clone()),
            not(q0.clone()),
        ]),
        and(vec![d.clone(), q2.clone(), q0.clone()]),
    ]);
    let p0 = or(vec![
        and(vec![not(q2.clone()), not(q1.clone())]),
        and(vec![q2.clone(), q1.clone(), q0.clone()]),
    ]);
    let p1 = or(vec![
        and(vec![not(q2.clone()), q0.clone()]),
        and(vec![not(q2.clone()), q1.clone()]),
    ]);
    let p2 = or(vec![
        and(vec![not(q2.clone()), q1.clone(), q0.clone()]),
        and(vec![q2.clone(), not(q1.clone())]),
    ]);
    let p3 = or(vec![
        and(vec![q2.clone(), q0.clone()]),
        and(vec![q2.clone(), q1.clone()]),
    ]);

    let mut gal = Gal16v8JedecExporter::new();
    gal.pin_mapping()
        .assign_pin("D", 2)
        .unwrap()
        .assign_pin("Q0", 12)
        .unwrap()
        .assign_pin("Q1", 13)
        .unwrap()
        .assign_pin("Q2", 14)
        .unwrap()
        .assign_pin("P0", 15)
        .unwrap()
        .assign_pin("P1", 16)
        .unwrap()
        .assign_pin("P2", 17)
        .unwrap()
        .assign_pin("P3", 18)
        .unwrap();
    gal.builder()
        .add_sequential("Q0", q0d)
        .unwrap()
        .add_sequential("Q1", q1d)
        .unwrap()
        .add_sequential("Q2", q2d)
        .unwrap()
        .add_combinatorial("P0", p0)
        .unwrap()
        .add_combinatorial("P1", p1)
        .unwrap()
        .add_combinatorial("P2", p2)
        .unwrap()
        .add_combinatorial("P3", p3)
        .unwrap();

    let s = gal.write_to_string().unwrap();
    let expected = "\u{2}Digital GAL16v8 assembler*\r\n\
QF2194*\r\n\
G0*\r\n\
F0*\r\n\
L256 11111111111111111111111111111111*\r\n\
L288 11111111111111111111110111111101*\r\n\
L320 11111111111111111111110111011111*\r\n\
L512 11111111111111111111111111111111*\r\n\
L544 11111111111111111111111011011101*\r\n\
L576 11111111111111111111110111101111*\r\n\
L768 11111111111111111111111111111111*\r\n\
L800 11111111111111111111111011111101*\r\n\
L832 11111111111111111111111011011111*\r\n\
L1024 11111111111111111111111111111111*\r\n\
L1056 11111111111111111111110111011101*\r\n\
L1088 11111111111111111111111011101111*\r\n\
L1280 10111111111111111111111011011101*\r\n\
L1312 10111111111111111111110111101111*\r\n\
L1344 01111111111111111111111011101110*\r\n\
L1376 01111111111111111111110111111101*\r\n\
L1408 11111111111111111111110111011110*\r\n\
L1536 10111111111111111111111111101101*\r\n\
L1568 10111111111111111111111111011110*\r\n\
L1600 01111111111111111111111111101110*\r\n\
L1632 01111111111111111111111111011101*\r\n\
L1792 11111111111111111111111111111110*\r\n\
L2048 01111111000000000000000000000000*\r\n\
L2112 00000000111110001111111111111111*\r\n\
L2144 11111111111111111111111111111111*\r\n\
L2176 111111111111111101*\r\n\
C5723*\r\n\
\u{3}CE43";
    assert_eq!(s, expected);
}

#[test]
fn gal16v8_jedec_combinatorial_matches_java_oracle() {
    let a = v("A");
    let b = v("B");
    let c = v("C");
    let y0 = or(vec![
        and(vec![not(a.clone()), not(b.clone()), c.clone()]),
        and(vec![not(a.clone()), b.clone(), not(c.clone())]),
        and(vec![a.clone(), not(b.clone()), not(c.clone())]),
        and(vec![a.clone(), b.clone(), c.clone()]),
    ]);
    let y1 = or(vec![
        and(vec![a.clone(), c.clone()]),
        and(vec![a.clone(), b.clone()]),
        and(vec![b.clone(), c.clone()]),
    ]);
    let mut gal = Gal16v8JedecExporter::new();
    gal.pin_mapping()
        .assign_pin("A", 2)
        .unwrap()
        .assign_pin("B", 3)
        .unwrap()
        .assign_pin("C", 4)
        .unwrap()
        .assign_pin("Y_1", 12)
        .unwrap()
        .assign_pin("Y_0", 13)
        .unwrap();
    gal.builder()
        .add_combinatorial("Y_0", y0)
        .unwrap()
        .add_combinatorial("Y_1", y1)
        .unwrap();
    let s = gal.write_to_string().unwrap();
    let expected = "\u{2}Digital GAL16v8 assembler*\r\n\
QF2194*\r\n\
G0*\r\n\
F0*\r\n\
L1536 10111011011111111111111111111111*\r\n\
L1568 10110111101111111111111111111111*\r\n\
L1600 01111011101111111111111111111111*\r\n\
L1632 01110111011111111111111111111111*\r\n\
L1792 01111111011111111111111111111111*\r\n\
L1824 01110111111111111111111111111111*\r\n\
L1856 11110111011111111111111111111111*\r\n\
L2048 00000011000000000000000000000000*\r\n\
L2112 00000000111111001111111111111111*\r\n\
L2144 11111111111111111111111111111111*\r\n\
L2176 111111111111111110*\r\n\
C244C*\r\n\
\u{3}5E24";
    assert_eq!(s, expected);
}

#[test]
fn gal16v8_jedec_combinatorial2_matches_java_oracle() {
    let mut gal = Gal16v8JedecExporter::new();
    for i in 1..=7 {
        let name = format!("Y_{i}");
        let expr = and(vec![v(&format!("A_{i}")), v(&format!("A_{}", i + 1))]);
        gal.builder().add_combinatorial(&name, expr).unwrap();
    }
    gal.pin_mapping()
        .assign_pin("A_1", 2)
        .unwrap()
        .assign_pin("A_2", 3)
        .unwrap()
        .assign_pin("A_3", 4)
        .unwrap()
        .assign_pin("A_4", 5)
        .unwrap()
        .assign_pin("A_5", 6)
        .unwrap()
        .assign_pin("A_6", 7)
        .unwrap()
        .assign_pin("A_7", 8)
        .unwrap()
        .assign_pin("A_8", 9)
        .unwrap()
        .assign_pin("Y_1", 12)
        .unwrap()
        .assign_pin("Y_2", 13)
        .unwrap()
        .assign_pin("Y_3", 14)
        .unwrap()
        .assign_pin("Y_4", 15)
        .unwrap()
        .assign_pin("Y_5", 16)
        .unwrap()
        .assign_pin("Y_6", 17)
        .unwrap()
        .assign_pin("Y_7", 18)
        .unwrap();
    let s = gal.write_to_string().unwrap();
    let expected = "\u{2}Digital GAL16v8 assembler*\r\n\
QF2194*\r\n\
G0*\r\n\
F0*\r\n\
L256 11111111111111111111111101110111*\r\n\
L512 11111111111111111111011101111111*\r\n\
L768 11111111111111110111011111111111*\r\n\
L1024 11111111111101110111111111111111*\r\n\
L1280 11111111011101111111111111111111*\r\n\
L1536 11110111011111111111111111111111*\r\n\
L1792 01110111111111111111111111111111*\r\n\
L2048 01111111000000000000000000000000*\r\n\
L2112 00000000100000001111111111111111*\r\n\
L2144 11111111111111111111111111111111*\r\n\
L2176 111111111111111110*\r\n\
C2465*\r\n\
\u{3}5D7E";
    assert_eq!(s, expected);
}

#[test]
fn gal22v10_jedec_pin13_matches_java_oracle() {
    let y = and(vec![v("Q0"), v("Q1"), v("Q2")]);
    let mut gal = Gal22v10JedecExporter::new();
    gal.pin_mapping()
        .assign_pin("Q0", 10)
        .unwrap()
        .assign_pin("Q1", 11)
        .unwrap()
        .assign_pin("Q2", 13)
        .unwrap()
        .assign_pin("Y", 23)
        .unwrap();
    gal.builder().add_combinatorial("Y", y).unwrap();
    let s = gal.write_to_string().unwrap();
    let expected = "\u{2}Digital GAL22v10 assembler*\r\n\
QF5892*\r\n\
G0*\r\n\
F0*\r\n\
L32 00000000000011111111111111111111*\r\n\
L64 11111111111111111111111111111111*\r\n\
L96 11111111111111111111111111110111*\r\n\
L128 01010000000000000000000000000000*\r\n\
L5792 00000000000000001100000000000000*\r\n\
C0AE3*\r\n\
\u{3}3205";
    assert_eq!(s, expected);
}

#[test]
fn cupl_gal16v8_matches_java_oracle() {
    let y0 = v("Y_0");
    let y1 = v("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![
        and(vec![not(y0.clone()), y1.clone()]),
        and(vec![y0.clone(), not(y1.clone())]),
    ]);
    let mut ce = CuplExporter::new("user", None);
    ce.set_project_name("test");
    ce.pin_mapping().parse_string("Y_0=12;Y_1=13;A=14").unwrap();
    ce.builder()
        .add_sequential("Y_0", y0s)
        .unwrap()
        .add_sequential("Y_1", y1s)
        .unwrap()
        .add_combinatorial("A", and(vec![y0, y1]))
        .unwrap();
    let s = ce.write_to_string().unwrap();
    let expected = "Name     test ;\r\n\
PartNo   00 ;\r\n\
Date     unknownDate ;\r\n\
Revision 01 ;\r\n\
Designer user ;\r\n\
Company  unknown ;\r\n\
Assembly None ;\r\n\
Location unknown ;\r\n\
Device   g16v8a ;\r\n\
\r\n\
/* inputs */\r\n\
PIN 1 = CLK;\r\n\
\r\n\
/* outputs */\r\n\
PIN 12 = Y_0;\r\n\
PIN 13 = Y_1;\r\n\
PIN 14 = A;\r\n\
\r\n\
/* sequential logic */\r\n\
Y_0.D = !Y_0;\r\n\
Y_1.D = (!Y_0 & Y_1) # (Y_0 & !Y_1);\r\n\
\r\n\
/* combinatorial logic */\r\n\
A = Y_0 & Y_1;\r\n";
    assert_eq!(s, expected);
}

#[test]
fn cupl_gal16v8_const_matches_java_oracle() {
    let mut ce = CuplExporter::new("user", None);
    ce.set_project_name("test");
    ce.pin_mapping().parse_string("A=14;B=15").unwrap();
    ce.builder()
        .add_combinatorial("A", Expression::one())
        .unwrap()
        .add_combinatorial("B", Expression::zero())
        .unwrap();
    let s = ce.write_to_string().unwrap();
    let expected = "Name     test ;\r\n\
PartNo   00 ;\r\n\
Date     unknownDate ;\r\n\
Revision 01 ;\r\n\
Designer user ;\r\n\
Company  unknown ;\r\n\
Assembly None ;\r\n\
Location unknown ;\r\n\
Device   g16v8a ;\r\n\
\r\n\
/* inputs */\r\n\
\r\n\
/* outputs */\r\n\
PIN 14 = A;\r\n\
PIN 15 = B;\r\n\
\r\n\
/* combinatorial logic */\r\n\
A = 'b'1;\r\n\
B = 'b'0;\r\n";
    assert_eq!(s, expected);
}

#[test]
fn cupl_gal22v10_matches_java_oracle() {
    let y0 = v("Y_0");
    let y1 = v("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![
        and(vec![not(y0.clone()), y1.clone()]),
        and(vec![y0.clone(), not(y1.clone())]),
    ]);
    let mut ce = Gal22v10CuplExporter::new("user", None);
    ce.set_project_name("test");
    ce.pin_mapping().parse_string("Y_0=14;Y_1=15;A=16").unwrap();
    ce.builder()
        .add_sequential("Y_0", y0s)
        .unwrap()
        .add_sequential("Y_1", y1s)
        .unwrap()
        .add_combinatorial("A", and(vec![y0, y1]))
        .unwrap();
    let s = ce.write_to_string().unwrap();
    let expected = "Name     test ;\r\n\
PartNo   00 ;\r\n\
Date     unknownDate ;\r\n\
Revision 01 ;\r\n\
Designer user ;\r\n\
Company  unknown ;\r\n\
Assembly None ;\r\n\
Location unknown ;\r\n\
Device   g22v10 ;\r\n\
\r\n\
ar = 'b'0 ;\r\n\
sp = 'b'0 ;\r\n\
\r\n\
/* inputs */\r\n\
PIN 1 = CLK;\r\n\
\r\n\
/* outputs */\r\n\
PIN 14 = Y_0;\r\n\
PIN 15 = Y_1;\r\n\
PIN 16 = A;\r\n\
\r\n\
/* sequential logic */\r\n\
Y_0.D = !Y_0;\r\n\
Y_0.ar = ar ;\r\n\
Y_0.sp = sp ;\r\n\
Y_1.D = (!Y_0 & Y_1) # (Y_0 & !Y_1);\r\n\
Y_1.ar = ar ;\r\n\
Y_1.sp = sp ;\r\n\
\r\n\
/* combinatorial logic */\r\n\
A = Y_0 & Y_1;\r\n";
    assert_eq!(s, expected);
}

#[test]
fn cupl_atf1502_matches_java_oracle() {
    let y0 = v("Y_0");
    let y1 = v("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![
        and(vec![not(y0.clone()), y1.clone()]),
        and(vec![y0.clone(), not(y1.clone())]),
    ]);
    let mut ce = ATFDevice::ATF1502PLCC44.cupl_exporter("user", None);
    ce.pin_mapping().parse_string("Y_0=4;Y_1=5;A=6").unwrap();
    ce.set_project_name("test");
    ce.builder()
        .add_sequential("Y_0", y0s)
        .unwrap()
        .add_sequential("Y_1", y1s)
        .unwrap()
        .add_combinatorial("A", and(vec![y0, y1]))
        .unwrap();
    let s = ce.write_to_string().unwrap();
    let expected = "Name     test ;\r\n\
PartNo   00 ;\r\n\
Date     unknownDate ;\r\n\
Revision 01 ;\r\n\
Designer user ;\r\n\
Company  unknown ;\r\n\
Assembly None ;\r\n\
Location unknown ;\r\n\
Device   f1502ispplcc44 ;\r\n\
\r\n\
ar = 'b'0 ;\r\n\
\r\n\
/* inputs */\r\n\
PIN 43 = CLK;\r\n\
\r\n\
/* outputs */\r\n\
PIN 4 = Y_0;\r\n\
PIN 5 = Y_1;\r\n\
PIN 6 = A;\r\n\
\r\n\
/* sequential logic */\r\n\
Y_0.D = !Y_0;\r\n\
Y_0.ck = CLK ;\r\n\
Y_0.ar = ar ;\r\n\
Y_1.D = (!Y_0 & Y_1) # (Y_0 & !Y_1);\r\n\
Y_1.ck = CLK ;\r\n\
Y_1.ar = ar ;\r\n\
\r\n\
/* combinatorial logic */\r\n\
A = Y_0 & Y_1;\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_combinatorial_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_combinatorial("Y", and(vec![v("A"), v("B")]))
        .unwrap()
        .add_combinatorial("X", or(vec![v("A1"), v("B1")]))
        .unwrap();
    tt2.pin_mapping().parse_string("X=21;Y=20").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 6 A+:4 A1+:5 B+:6 B1+:8 Y+:20 X+:21\r\n\
.i 4\r\n\
.o 2\r\n\
.type f\r\n\
.ilb A A1 B B1\r\n\
.ob Y X\r\n\
.phase 11\r\n\
.p 3\r\n\
1-1- 10\r\n\
-1-- 01\r\n\
---1 01\r\n\
.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_sequential_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_sequential("Yn", and(vec![v("A"), not(v("Yn"))]))
        .unwrap();
    tt2.pin_mapping().parse_string("Yn=5").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 3 A+:4 CLK+:43 Yn+:5\r\n\
.i 3\r\n\
.o 3\r\n\
.type f\r\n\
.ilb A CLK Yn.Q\r\n\
.ob Yn.REG Yn.AR Yn.C\r\n\
.phase 111\r\n\
.p 3\r\n\
1-0 100\r\n\
-1- 001\r\n\
--- 000\r\n\
.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_sequential2_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_sequential("Yn", and(vec![v("A"), not(v("Yn"))]))
        .unwrap()
        .add_sequential("Xn", or(vec![v("B"), not(v("Xn"))]))
        .unwrap();
    tt2.pin_mapping().parse_string("Xn=8;Yn=6").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 5 A+:4 B+:5 CLK+:43 Yn+:6 Xn+:8\r\n\
.i 5\r\n\
.o 6\r\n\
.type f\r\n\
.ilb A B CLK Xn.Q Yn.Q\r\n\
.ob Yn.REG Yn.AR Yn.C Xn.REG Xn.AR Xn.C\r\n\
.phase 111111\r\n\
.p 5\r\n\
1---0 100000\r\n\
-1--- 000100\r\n\
--1-- 001001\r\n\
---0- 000100\r\n\
----- 000000\r\n\
.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_constants_seq_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_sequential("Yn", Expression::one())
        .unwrap()
        .add_sequential("Xn", Expression::zero())
        .unwrap();
    tt2.pin_mapping().parse_string("Xn=8;Yn=6").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 3 CLK+:43 Yn+:6 Xn+:8\r\n\
.i 3\r\n\
.o 6\r\n\
.type f\r\n\
.ilb CLK Xn.Q Yn.Q\r\n\
.ob Yn.REG Yn.AR Yn.C Xn.REG Xn.AR Xn.C\r\n\
.phase 111111\r\n\
.p 2\r\n\
1-- 001001\r\n\
--- 100000\r\n\
.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_constants_comb_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_combinatorial("Yn", Expression::zero())
        .unwrap()
        .add_combinatorial("Xn", Expression::one())
        .unwrap();
    tt2.pin_mapping().parse_string("Xn=8;Yn=6").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 2 Yn+:6 Xn+:8\r\n\
.i 0\r\n\
.o 2\r\n\
.type f\r\n\
.ob Yn Xn\r\n\
.phase 11\r\n\
.p 1\r\n 01\r\n.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_renaming_matches_java_oracle() {
    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_combinatorial("Y^l", and(vec![v("A"), v("B")]))
        .unwrap()
        .add_combinatorial("X^l", or(vec![v("A1"), v("B1")]))
        .unwrap();
    tt2.pin_mapping().parse_string("X^l=21;Y^l=20").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 6 A+:4 A1+:5 B+:6 B1+:8 Yl+:20 Xl+:21\r\n\
.i 4\r\n\
.o 2\r\n\
.type f\r\n\
.ilb A A1 B B1\r\n\
.ob Yl Xl\r\n\
.phase 11\r\n\
.p 3\r\n\
1-1- 10\r\n\
-1-- 01\r\n\
---1 01\r\n\
.e\r\n";
    assert_eq!(s, expected);

    let mut tt2 = TT2Exporter::new("unknown");
    tt2.pin_mapping()
        .set_avail_bidirectional(&[4, 5, 6, 8, 20, 21]);
    tt2.builder()
        .add_sequential("Y^n", and(vec![v("A"), not(v("Y^n"))]))
        .unwrap();
    tt2.pin_mapping().parse_string("Y^n=5").unwrap();
    let s = tt2.write_to_string().unwrap();
    let expected = "#$ TOOL CUPL\r\n\
# Berkeley PLA format generated using Digital\r\n\
#$ TITLE  unknown\r\n\
#$ DEVICE  f1502ispplcc44\r\n\
#$ PINS 3 A+:4 CLK+:43 Yn+:5\r\n\
.i 3\r\n\
.o 3\r\n\
.type f\r\n\
.ilb A CLK Yn.Q\r\n\
.ob Yn.REG Yn.AR Yn.C\r\n\
.phase 111\r\n\
.p 3\r\n\
1-0 100\r\n\
-1- 001\r\n\
--- 000\r\n\
.e\r\n";
    assert_eq!(s, expected);
}

#[test]
fn tt2_check_name_matches_java_oracle() {
    for ok in ["a0", "b_0", "c", "Cc"] {
        assert!(TT2Exporter::check_name(ok).is_ok(), "{ok}");
    }
    for bad in [" a", "a ", "0a", "a+2", "a,2"] {
        assert!(TT2Exporter::check_name(bad).is_err(), "{bad}");
    }
}

#[test]
fn atf_devices_and_chn() {
    assert_eq!(ATFDevice::ATF1502PLCC44.tt2_dev_name(), "f1502ispplcc44");
    assert_eq!(ATFDevice::ATF1502PLCC44.clock_pin(), 43);
    assert_eq!(ATFDevice::ATF1508PQFP160.clock_pin(), 139);
    assert_eq!(
        ATFDevice::ATF1508PQFP160.pins().len(),
        160 - 4 - 8 - 2 - 6 - 44
    );
    assert_eq!(ATFDevice::ATF1504PLCC84.pins().len(), 84 - 4 - 8 - 2 - 6);
    assert_eq!(
        ATFDevice::ATF1502PLCC44.create_chn("test.jed"),
        "1 4 1 0 \r\n\r\nATF1502AS\r\n10\r\n1\r\ntest.jed\r\n"
    );
}

#[test]
fn pin_map_basics() {
    let mut pm = PinMap::new();
    pm.set_avail_inputs(&[2, 3]).set_avail_outputs(&[12, 13]);
    assert_eq!(pm.get_input_for("A").unwrap(), 2);
    assert_eq!(pm.get_input_for("B").unwrap(), 3);
    assert_eq!(pm.get_output_for("Y").unwrap(), 12);
    assert!(pm.assign_pin("A", 4).is_err());
    assert!(pm.parse_string("C=5").is_ok());
    assert_eq!(pm.get_clock_pin(), 0);
    pm.set_clock_pin(1);
    assert_eq!(pm.get_clock_pin(), 1);
}
