use crate::{
    BoxSelectMode, Camera, DrawCommand, DrawOptions, ElementShape, GridStyle, Palette, Rect,
    Schematic, Vec2, build_draw_list, wire_level_color,
};
use digital_components::pins::{
    ElemPin, PinDir, custom_element_pins, element_pins, subcircuit_ports,
};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::Pull;
use digital_formats::{CircuitData, DigElement, DigFile, DigWire};
use std::path::Path;

fn elem(name: &str, attrs: Attrs, pos: (i64, i64)) -> DigElement {
    DigElement {
        element_name: name.to_string(),
        attributes: attrs,
        pos,
    }
}

fn circuit(elements: Vec<DigElement>, wires: Vec<((i64, i64), (i64, i64))>) -> CircuitData {
    CircuitData {
        version: "1".to_string(),
        attributes: Attrs::new(),
        elements,
        wires: wires
            .into_iter()
            .map(|(p1, p2)| DigWire { p1, p2 })
            .collect(),
        origin: None,
    }
}

fn rotation_attr(rot: i64) -> AttrValue {
    AttrValue::Tagged {
        tag: "rotation".to_string(),
        attrs: vec![("rotation".to_string(), rot.to_string())],
        children: Vec::new(),
        text: String::new(),
    }
}

fn approx_pt(a: Vec2, b: Vec2) {
    assert!(
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
        "{a:?} != {b:?}"
    );
}

fn assert_same_pins(actual: &[ElemPin], expected: &[ElemPin]) {
    assert_eq!(actual.len(), expected.len());
    for (a, b) in actual.iter().zip(expected) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.dir, b.dir);
        assert_eq!(a.pos, b.pos);
        assert_eq!(a.pull, b.pull);
    }
}

#[test]
fn rotated_mirrored_pins_and_bodies_match_pins_rs() {
    let names = [
        "And",
        "NAnd",
        "Or",
        "NOr",
        "XOr",
        "XNOr",
        "Not",
        "Multiplexer",
        "In",
        "Out",
        "LED",
        "Clock",
        "Const",
        "Tunnel",
        "PullUp",
    ];
    for name in names {
        for rot in 0..4i64 {
            for mirror in [false, true] {
                let mut attrs = Attrs::new();
                attrs.insert("rotation", rotation_attr(rot));
                attrs.insert("mirror", AttrValue::text(mirror.to_string()));
                let dig_el = elem(name, attrs, (200, 140));
                let expected = element_pins(&dig_el).unwrap();
                let scene = Schematic::from_circuit(&circuit(vec![dig_el], vec![]));
                assert_eq!(scene.elements.len(), 1);
                let el = &scene.elements[0];
                assert_eq!(el.index, 0);
                assert_eq!(el.rotation, rot as u8);
                assert_eq!(el.mirror, mirror);
                assert_same_pins(&el.pins, &expected);
                assert!(el.body.w > 0.0 && el.body.h > 0.0);
                assert!(el.body.w.is_finite() && el.body.h.is_finite());
                for (i, _) in expected.iter().enumerate() {
                    let lp = el.pin_local_pos(i).unwrap();
                    approx_pt(el.local_to_world(lp), el.pin_world_pos(i).unwrap());
                }
                assert_eq!(el.local_rect_to_world(el.local_body), el.body);
                let back = el.world_rect_to_local(el.body);
                assert!((back.x - el.local_body.x).abs() < 1e-3);
                assert!((back.y - el.local_body.y).abs() < 1e-3);
                if name == "PullUp" {
                    assert_eq!(el.pins[0].pull, Pull::PullUp);
                }
            }
        }
    }
    assert_eq!(ElementShape::from_name("XOr"), ElementShape::Xor);
    assert_eq!(
        ElementShape::from_name("FullAdder.dig"),
        ElementShape::Generic
    );
}

#[test]
fn parses_real_xml_and_preserves_top_level_indices() {
    let xml = r#"<circuit><version>1</version><visualElements>
      <visualElement><elementName>Testcase</elementName><pos x="0" y="0"/></visualElement>
      <visualElement><elementName>And</elementName><elementAttributes>
        <entry><string>Label</string><string>G1</string></entry>
        <entry><string>rotation</string><rotation rotation="2"/></entry>
      </elementAttributes><pos x="100" y="100"/></visualElement>
      <visualElement><elementName>Rectangle</elementName><elementAttributes>
        <entry><string>RectWidth</string><int>4</int></entry>
        <entry><string>RectHeight</string><int>3</int></entry>
      </elementAttributes><pos x="0" y="200"/></visualElement>
    </visualElements><wires><wire><p1 x="0" y="0"/><p2 x="100" y="0"/></wire></wires></circuit>"#;
    let file = DigFile::parse(xml, None).unwrap();
    let data = file.circuit();
    let scene = Schematic::from_circuit(&data);
    assert_eq!(scene.elements.len(), 2);
    assert_eq!(scene.elements[0].index, 1);
    assert_eq!(scene.elements[0].rotation, 2);
    assert_eq!(scene.elements[0].label(), "G1");
    assert_eq!(scene.elements[1].index, 2);
    assert_eq!(scene.elements[1].shape, ElementShape::Rectangle);
    assert!(scene.elements[1].pins.is_empty());
    assert_eq!(scene.wires.len(), 1);
    assert_eq!(scene.wires[0], (Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)));
    assert!(scene.bbox.x <= 0.0 && scene.bbox.right() >= 100.0);

    let local_body = scene.elements[0].body;
    let hit = scene.hit_test(local_body.center(), 1.0);
    assert_eq!(hit, Some(crate::Hit::Element(1)));
}

#[test]
fn hit_priority_zoom_radius_and_box_selection() {
    let and = elem("And", Attrs::new(), (100, 100));
    let inp = elem("In", Attrs::new(), (400, 400));
    let data = circuit(
        vec![elem("Testcase", Attrs::new(), (0, 0)), and, inp],
        vec![
            ((0, 0), (100, 0)),
            ((200, 200), (300, 200)),
            ((500, 500), (520, 500)),
        ],
    );
    let scene = Schematic::from_circuit(&data);
    assert_eq!(scene.elements.len(), 2);
    assert_eq!(scene.elements[0].index, 1);

    // Pin beats body/wire; And pins are (100,100), (100,120), (160,120).
    assert_eq!(
        scene.hit_test(Vec2::new(100.0, 100.0), 1.0),
        Some(crate::Hit::Pin {
            element: 1,
            pin_index: 0
        })
    );
    // Interior body point away from pin pick circles.
    assert_eq!(
        scene.hit_test(Vec2::new(130.0, 110.0), 1.0),
        Some(crate::Hit::Element(1))
    );
    // Screen-scaled pin pick radius: 6 world units hits at zoom 1 (8px -> 8u),
    // but not at zoom 2 (8px -> 4u).
    let near_pin = Vec2::new(106.0, 100.0);
    assert!(matches!(
        scene.hit_test(near_pin, 1.0),
        Some(crate::Hit::Pin { .. })
    ));
    assert_eq!(scene.hit_test(near_pin, 2.0), None);

    // Wire hit and screen-scaled wire threshold.
    assert_eq!(
        scene.hit_test(Vec2::new(50.0, 3.0), 1.0),
        Some(crate::Hit::Wire(0))
    );
    assert_eq!(scene.hit_test(Vec2::new(50.0, 3.0), 3.0), None);

    // Intersect selects touching/crossing items; Contain requires full enclosure.
    let touching = Rect::new(40.0, -10.0, 80.0, 20.0);
    let sel_i = scene.box_select(touching, BoxSelectMode::Intersect);
    assert!(sel_i.elements.is_empty());
    assert_eq!(sel_i.wires, vec![0]);
    let sel_c = scene.box_select(touching, BoxSelectMode::Contain);
    assert!(sel_c.wires.is_empty());

    // Reversed rubber-band corners normalize cleanly.
    let reversed = Rect::new(155.0, 160.0, -50.0, -80.0);
    let sel = scene.box_select(reversed, BoxSelectMode::Contain);
    assert_eq!(sel.elements, vec![1]);
    assert!(sel.wires.is_empty());

    // Partial overlap is only selected in Intersect mode.
    let partial = Rect::new(130.0, 90.0, 40.0, 40.0);
    assert_eq!(
        scene.box_select(partial, BoxSelectMode::Intersect).elements,
        vec![1]
    );
    assert!(
        scene
            .box_select(partial, BoxSelectMode::Contain)
            .elements
            .is_empty()
    );
}

#[test]
fn custom_pin_resolver_and_subcircuit_children() {
    let mut a_in = Attrs::new();
    a_in.insert("Label", AttrValue::text("A"));
    let mut y_out = Attrs::new();
    y_out.insert("Label", AttrValue::text("Y"));
    let child = circuit(
        vec![elem("In", a_in, (0, 0)), elem("Out", y_out, (200, 40))],
        vec![],
    );

    let mut attrs = Attrs::new();
    attrs.insert("rotation", AttrValue::text("1"));
    attrs.insert("mirror", AttrValue::text("true"));
    let parent = circuit(vec![elem("sub/MyBlock.dig", attrs, (500, 600))], vec![]);

    let plain = Schematic::from_circuit(&parent);
    assert_eq!(plain.elements[0].shape, ElementShape::Generic);
    assert!(plain.elements[0].pins.is_empty());

    let ports = subcircuit_ports(&child).unwrap();
    let expected = custom_element_pins(&parent.elements[0], &child, &ports).unwrap();
    assert_eq!(expected.len(), 2);

    let scene = Schematic::from_circuit_with_children(&parent, |name| {
        if name == "sub/MyBlock.dig" {
            Some(&child)
        } else {
            None
        }
    });
    assert_same_pins(&scene.elements[0].pins, &expected);

    let via_fn = Schematic::from_circuit_with(&parent, |_| Some(expected.clone()));
    assert_same_pins(&via_fn.elements[0].pins, &expected);

    // Rotated output/input pin positions still round-trip through local space.
    let el = &scene.elements[0];
    for i in 0..el.pins.len() {
        approx_pt(
            el.local_to_world(el.pin_local_pos(i).unwrap()),
            el.pin_world_pos(i).unwrap(),
        );
    }
}

#[test]
fn minimized_shape_builds_child_geometry_pins_and_draws() {
    let mut a_in = Attrs::new();
    a_in.insert("Label", AttrValue::text("A"));
    let mut b_in = Attrs::new();
    b_in.insert("Label", AttrValue::text("B"));
    let mut y_out = Attrs::new();
    y_out.insert("Label", AttrValue::text("Y"));
    let mut child_attrs = Attrs::new();
    child_attrs.insert("Label", AttrValue::text("MyBlock"));
    let child = CircuitData {
        version: "1".to_string(),
        attributes: child_attrs,
        elements: vec![
            elem("In", a_in, (0, 0)),
            elem("In", b_in, (0, 40)),
            elem("And", Attrs::new(), (100, 40)),
            elem("Out", y_out, (200, 40)),
        ],
        wires: vec![DigWire {
            p1: (0, 0),
            p2: (100, 40),
        }],
        origin: None,
    };

    let mut attrs = Attrs::new();
    attrs.insert("Label", AttrValue::text("U1"));
    attrs.insert("shapeType", AttrValue::text("MINIMIZED"));
    let parent = circuit(vec![elem("sub/MyBlock.dig", attrs, (500, 600))], vec![]);
    let scene = Schematic::from_circuit_with_children(&parent, |name| {
        if name == "sub/MyBlock.dig" {
            Some(&child)
        } else {
            None
        }
    });
    let el = &scene.elements[0];
    assert_eq!(el.shape, ElementShape::Minimized);
    let m = el.minimized.as_ref().expect("minimized geometry");
    assert_eq!(m.name, "MyBlock");
    assert_eq!(m.label, "U1");
    assert_eq!(m.min, Vec2::new(0.0, 0.0));
    assert_eq!(m.outer.len(), 4);
    assert_eq!(el.pins.len(), 3);
    assert_eq!(el.pins[0].name, "A");
    assert_eq!(el.pins[0].dir, PinDir::Input);
    assert_eq!(el.pins[0].pos, (500, 600));
    assert_eq!(el.pins[1].name, "B");
    assert_eq!(el.pins[1].pos, (500, 620));
    assert_eq!(el.pins[2].name, "Y");
    assert_eq!(el.pins[2].dir, PinDir::Output);
    assert_eq!(el.pins[2].pos, (600, 620));
    assert!(el.body.w > 0.0 && el.body.h > 0.0);

    let camera = Camera {
        center: Vec2::new(550.0, 610.0),
        zoom: 1.0,
        viewport_w: 800.0,
        viewport_h: 600.0,
    };
    let palette = Palette::default();
    let list = build_draw_list(&scene, &camera, &palette, &DrawOptions::default());
    let texts: Vec<&str> = list
        .iter()
        .filter_map(|c| match c {
            DrawCommand::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"U1"));
    assert!(texts.contains(&"MyBlock"));
    let dashed = list
        .iter()
        .filter(|c| matches!(c, DrawCommand::Line { color, .. } if *color == palette.body_stroke))
        .count();
    assert!(
        dashed >= 4,
        "expected dashed outer frame, got {dashed} lines"
    );

    let low_camera = Camera {
        zoom: 0.3,
        ..camera
    };
    let low = build_draw_list(&scene, &low_camera, &palette, &DrawOptions::default());
    assert!(low.iter().any(|c| matches!(
        c,
        DrawCommand::Path {
            closed: true,
            stroke: Some(_),
            ..
        }
    )));
    assert!(low.iter().any(|c| matches!(
        c,
        DrawCommand::Text { text, .. } if text == "U1"
    )));
}

#[test]
fn minimized_shape_loader_and_rotated_mirrored_pins() {
    let mut a_in = Attrs::new();
    a_in.insert("Label", AttrValue::text("A"));
    let mut b_in = Attrs::new();
    b_in.insert("Label", AttrValue::text("B"));
    let mut y_out = Attrs::new();
    y_out.insert("Label", AttrValue::text("Y"));
    let child = circuit(
        vec![
            elem("In", a_in, (0, 0)),
            elem("In", b_in, (0, 40)),
            elem("Out", y_out, (200, 40)),
        ],
        vec![],
    );
    let mut attrs = Attrs::new();
    attrs.insert("rotation", AttrValue::text("1"));
    attrs.insert("mirror", AttrValue::text("true"));
    attrs.insert("shapeType", AttrValue::text("MINIMIZED"));
    let parent = circuit(vec![elem("sub/MyBlock.dig", attrs, (500, 600))], vec![]);
    let scene = Schematic::from_circuit_with_loader(&parent, |name| {
        if name == "sub/MyBlock.dig" {
            Some(child.clone())
        } else {
            None
        }
    });
    let el = &scene.elements[0];
    assert_eq!(el.shape, ElementShape::Minimized);
    assert_eq!(el.rotation, 1);
    assert!(el.mirror);
    assert_eq!(el.pins[0].pos, (500, 600));
    assert_eq!(el.pins[1].pos, (480, 600));
    assert_eq!(el.pins[2].pos, (480, 500));
    assert!(el.minimized.is_some());
}

#[test]
fn real_corpus_circuit_builds_and_draws_when_present() {
    let path = Path::new("D:/digital-ref/Digital/src/test/resources/dig/test/highz.dig");
    if !path.exists() {
        return;
    }
    let file = DigFile::read(path).expect("readable reference .dig");
    let data = file.circuit();
    let scene = Schematic::from_circuit(&data);
    assert!(!scene.elements.is_empty());
    assert!(scene.bbox.w.is_finite() && scene.bbox.h.is_finite());

    let mut checked_pins = 0usize;
    for el in &scene.elements {
        let source = &data.elements[el.index];
        if let Ok(expected) = element_pins(source) {
            assert_same_pins(&el.pins, &expected);
            checked_pins += expected.len();
        }
    }
    assert!(checked_pins > 0);
    let first_pin = scene
        .elements
        .iter()
        .flat_map(|e| e.pins.iter())
        .map(|p| Vec2::new(p.pos.0 as f32, p.pos.1 as f32))
        .next()
        .unwrap();
    assert!(matches!(
        scene.hit_test(first_pin, 1.0),
        Some(crate::Hit::Pin { .. })
    ));

    let mut cam = Camera {
        viewport_w: 1200.0,
        viewport_h: 800.0,
        ..Camera::default()
    };
    cam.fit(scene.bbox, 30.0);
    let dl = build_draw_list(&scene, &cam, &Palette::default(), &DrawOptions::default());
    assert!(!dl.is_empty());
}

#[test]
fn lod_hides_pin_names_then_simplifies_bodies() {
    let mut attrs = Attrs::new();
    attrs.insert("Label", AttrValue::text("G7"));
    let scene = Schematic::from_circuit(&circuit(vec![elem("And", attrs, (100, 100))], vec![]));

    let mut cam = Camera {
        center: Vec2::new(120.0, 110.0),
        zoom: 1.0,
        viewport_w: 800.0,
        viewport_h: 600.0,
    };
    let opts = DrawOptions {
        show_grid: false,
        ..DrawOptions::default()
    };
    let palette = Palette::default();

    let full = build_draw_list(&scene, &cam, &palette, &opts);
    assert!(full.iter().any(|c| matches!(c, DrawCommand::Path { .. })));
    assert!(full.iter().any(|c| matches!(c, DrawCommand::Circle { .. })));
    assert!(
        full.iter()
            .any(|c| matches!(c, DrawCommand::Text { text, .. } if text == "In_1"))
    );
    assert!(
        full.iter()
            .any(|c| matches!(c, DrawCommand::Text { text, .. } if text == "G7"))
    );

    cam.zoom = 0.59;
    let no_pin_names = build_draw_list(&scene, &cam, &palette, &opts);
    assert!(
        !no_pin_names
            .iter()
            .any(|c| matches!(c, DrawCommand::Text { text, .. } if text == "In_1"))
    );
    assert!(
        no_pin_names
            .iter()
            .any(|c| matches!(c, DrawCommand::Circle { .. }))
    );

    cam.zoom = 0.39;
    let simplified = build_draw_list(&scene, &cam, &palette, &opts);
    assert!(
        !simplified
            .iter()
            .any(|c| matches!(c, DrawCommand::Circle { .. }))
    );
    assert!(
        !simplified
            .iter()
            .any(|c| matches!(c, DrawCommand::Line { .. }))
    );
    assert!(
        simplified
            .iter()
            .any(|c| matches!(c, DrawCommand::Path { fill: None, .. }))
    );
    assert!(
        simplified
            .iter()
            .any(|c| matches!(c, DrawCommand::Text { text, .. } if text == "G7"))
    );
}

#[test]
fn wire_level_colours_selection_and_overlays_map_to_palette() {
    let palette = Palette::default();
    assert_eq!(wire_level_color(&palette, None), palette.wire_low);
    assert_eq!(wire_level_color(&palette, Some(0)), palette.wire_low);
    assert_eq!(wire_level_color(&palette, Some(1)), palette.wire_high);
    assert_eq!(wire_level_color(&palette, Some(2)), palette.wire_z);
    assert_eq!(wire_level_color(&palette, Some(3)), palette.wire_x);
    assert_eq!(wire_level_color(&palette, Some(9)), palette.wire_x);

    let data = circuit(
        vec![elem("And", Attrs::new(), (300, 100))],
        vec![
            ((0, 0), (100, 0)),
            ((0, 20), (100, 20)),
            ((0, 40), (100, 40)),
            ((0, 60), (100, 60)),
            ((0, 80), (100, 80)),
        ],
    );
    let scene = Schematic::from_circuit(&data);
    let cam = Camera {
        center: Vec2::new(150.0, 50.0),
        zoom: 1.0,
        viewport_w: 600.0,
        viewport_h: 400.0,
    };
    let levels = [Some(0), Some(1), Some(2), Some(3), None];
    let opts = DrawOptions {
        show_grid: false,
        wire_levels: Some(&levels),
        ..DrawOptions::default()
    };
    let dl = build_draw_list(&scene, &cam, &palette, &opts);
    let expected = [
        palette.wire_low,
        palette.wire_high,
        palette.wire_z,
        palette.wire_x,
        palette.wire_low,
    ];
    for (i, &(a, b)) in scene.wires.iter().enumerate() {
        let from = cam.world_to_screen(a);
        let to = cam.world_to_screen(b);
        let found = dl.iter().find_map(|c| match c {
            DrawCommand::Line {
                from: f,
                to: t,
                color,
                ..
            } if *f == from && *t == to => Some(*color),
            _ => None,
        });
        assert_eq!(found, Some(expected[i]), "wire {i}");
    }

    // Un-simulated default colouring and selection override.
    let un_sim = DrawOptions {
        show_grid: false,
        selected_wires: &[0],
        ..DrawOptions::default()
    };
    let dl2 = build_draw_list(&scene, &cam, &palette, &un_sim);
    let selected_wire_core = dl2.iter().any(|c| {
        matches!(
            c,
            DrawCommand::Line { from, color, .. }
                if *from == cam.world_to_screen(scene.wires[0].0)
                    && *color == palette.body_stroke_selected
        )
    });
    assert!(selected_wire_core);

    // Element selection, hovered pin, marquee and wire preview.
    let pin_hit = crate::Hit::Pin {
        element: 0,
        pin_index: 1,
    };
    let sel_opts = DrawOptions {
        show_grid: false,
        selected_elements: &[0],
        hover: Some(pin_hit),
        marquee: Some(Rect::new(10.0, 10.0, 50.0, 30.0)),
        wire_preview: Some((Vec2::new(0.0, 0.0), Vec2::new(50.0, 50.0))),
        ..DrawOptions::default()
    };
    let sel_dl = build_draw_list(&scene, &cam, &palette, &sel_opts);
    assert!(sel_dl.iter().any(|c| matches!(
        c,
        DrawCommand::Path {
            fill: Some(f),
            stroke: Some(s),
            ..
        } if *f == palette.body_fill && *s == palette.body_stroke_selected
    )));
    assert!(sel_dl.iter().any(|c| matches!(
        c,
        DrawCommand::Circle { fill: Some(f), .. } if *f == palette.pin_selected
    )));
    assert!(sel_dl.iter().any(|c| matches!(
        c,
        DrawCommand::Rect {
            fill: Some(f),
            ..
        } if *f == palette.rubber_fill
    )));
    assert!(sel_dl.iter().any(|c| matches!(
        c,
        DrawCommand::Path { fill: Some(f), .. } if *f == palette.handle_fill
    )));
    assert!(sel_dl.iter().any(|c| matches!(
        c,
        DrawCommand::Line { color, .. } if *color == palette.body_stroke_selected
    )));
}

#[test]
fn grid_modes_and_viewport_culling_work() {
    let scene = Schematic::from_circuit(&circuit(vec![elem("And", Attrs::new(), (0, 0))], vec![]));
    let palette = Palette::default();
    let cam = Camera {
        center: Vec2::ZERO,
        zoom: 1.0,
        viewport_w: 400.0,
        viewport_h: 300.0,
    };

    let lines = build_draw_list(
        &scene,
        &cam,
        &palette,
        &DrawOptions {
            show_grid: true,
            grid_style: GridStyle::Lines,
            ..DrawOptions::default()
        },
    );
    assert!(lines.iter().any(|c| matches!(
        c,
        DrawCommand::Line { color, .. } if *color == palette.grid_minor || *color == palette.grid_major
    )));

    let dots = build_draw_list(
        &scene,
        &cam,
        &palette,
        &DrawOptions {
            show_grid: true,
            grid_style: GridStyle::Dots,
            ..DrawOptions::default()
        },
    );
    assert!(dots.iter().any(|c| matches!(
        c,
        DrawCommand::Circle { fill: Some(color), .. } if *color == palette.grid_minor || *color == palette.grid_major
    )));

    // Far-away camera culls every element and wire.
    let far_cam = Camera {
        center: Vec2::new(100_000.0, 100_000.0),
        zoom: 1.0,
        viewport_w: 400.0,
        viewport_h: 300.0,
    };
    let culled = build_draw_list(
        &scene,
        &far_cam,
        &palette,
        &DrawOptions {
            show_grid: false,
            ..DrawOptions::default()
        },
    );
    assert!(culled.is_empty());
}

#[test]
fn hit_test_screen_and_pin_direction_types() {
    let scene =
        Schematic::from_circuit(&circuit(vec![elem("Out", Attrs::new(), (50, 60))], vec![]));
    assert_eq!(scene.elements[0].pins[0].dir, PinDir::Input);
    let cam = Camera {
        center: Vec2::ZERO,
        zoom: 2.0,
        viewport_w: 800.0,
        viewport_h: 600.0,
    };
    let screen = cam.world_to_screen(Vec2::new(50.0, 60.0));
    assert_eq!(
        scene.hit_test_screen(screen, &cam),
        Some(crate::Hit::Pin {
            element: 0,
            pin_index: 0
        })
    );
    assert!(scene.element_by_index(0).is_some());
    assert!(scene.element_by_index(99).is_none());
}

#[test]
fn wire_flow_dirs_follow_source_to_sink() {
    let probe = Schematic::from_circuit(&circuit(
        vec![
            elem("In", Attrs::new(), (0, 0)),
            elem("LED", Attrs::new(), (200, 0)),
        ],
        vec![],
    ));
    let src = probe.elements[0].pins[0].pos;
    let sink = probe.elements[1].pins[0].pos;
    let mid = ((src.0 + sink.0) / 2, src.1);
    let scene = Schematic::from_circuit(&circuit(
        vec![
            elem("In", Attrs::new(), (0, 0)),
            elem("LED", Attrs::new(), (200, 0)),
        ],
        vec![(mid, src), (sink, mid)],
    ));
    let dirs = crate::draw::wire_flow_dirs(&scene);
    let src_v = Vec2::new(src.0 as f32, src.1 as f32);
    let sink_v = Vec2::new(sink.0 as f32, sink.1 as f32);
    let mid_v = Vec2::new(mid.0 as f32, mid.1 as f32);
    assert_eq!(dirs[0], (src_v, mid_v));
    assert_eq!(dirs[1], (mid_v, sink_v));
}

#[test]
fn wire_flow_pulses_only_on_high_wires() {
    let probe = Schematic::from_circuit(&circuit(
        vec![
            elem("In", Attrs::new(), (0, 0)),
            elem("LED", Attrs::new(), (200, 0)),
        ],
        vec![],
    ));
    let src = probe.elements[0].pins[0].pos;
    let sink = probe.elements[1].pins[0].pos;
    let scene = Schematic::from_circuit(&circuit(
        vec![
            elem("In", Attrs::new(), (0, 0)),
            elem("LED", Attrs::new(), (200, 0)),
        ],
        vec![(src, sink)],
    ));
    let cam = Camera {
        center: Vec2::new((src.0 + sink.0) as f32 * 0.5, src.1 as f32),
        zoom: 1.0,
        viewport_w: 800.0,
        viewport_h: 600.0,
    };
    let palette = Palette::default();
    let count_circles = |level: Option<u8>| {
        let levels = [level];
        let list = build_draw_list(
            &scene,
            &cam,
            &palette,
            &DrawOptions {
                show_grid: false,
                wire_levels: Some(&levels),
                flow_phase: Some(0.4),
                ..DrawOptions::default()
            },
        );
        list.iter()
            .filter(|c| matches!(c, DrawCommand::Circle { .. }))
            .count()
    };
    let high = count_circles(Some(1));
    let low = count_circles(Some(0));
    assert!(
        high > low,
        "expected flow pulses on high wire: {high} vs {low}"
    );
    assert_eq!(low, count_circles(None));
}

#[test]
fn dedicated_symbols_map_and_draw() {
    let names = [
        "Relay",
        "RelayDT",
        "NFET",
        "PFET",
        "FGNFET",
        "FGPFET",
        "Diode",
        "DiodeForward",
        "DiodeBackward",
        "Fuse",
        "PullUp",
        "PullDown",
        "Probe",
        "PinControl",
        "Multiplexer",
        "Demultiplexer",
        "Decoder",
        "Splitter",
        "BusSplitter",
        "Driver",
        "DriverInvSel",
        "Break",
        "Delay",
        "SwitchDT",
        "TransGate",
        "BitSelector",
        "Button",
        "ButtonLED",
        "LightBulb",
        "RGBLED",
        "PolarityAwareLED",
        "Reset",
        "Ground",
        "VDD",
        "NotConnected",
        "ScopeTrigger",
        "AsyncSeq",
        "DipSwitch",
    ];
    let cam = Camera {
        center: Vec2::new(100.0, 100.0),
        zoom: 1.0,
        viewport_w: 800.0,
        viewport_h: 600.0,
    };
    let palette = Palette::default();
    for name in names {
        let shape = ElementShape::from_name(name);
        assert!(
            shape.is_custom_symbol(),
            "{name} should have a dedicated symbol"
        );
        let el = elem(name, Attrs::new(), (100, 100));
        let scene = Schematic::from_circuit(&circuit(vec![el], vec![]));
        assert_eq!(scene.elements.len(), 1, "{name}");
        let el = &scene.elements[0];
        assert!(el.body.w > 0.0 && el.body.h > 0.0, "{name} body");
        let list = build_draw_list(
            &scene,
            &cam,
            &palette,
            &DrawOptions {
                show_grid: false,
                ..DrawOptions::default()
            },
        );
        assert!(list.len() >= 2, "{name} should draw symbol primitives");
    }
    assert_eq!(ElementShape::from_name("RS_FF"), ElementShape::Generic);
    assert_eq!(
        ElementShape::from_name("RAMDualPort"),
        ElementShape::Generic
    );
}
