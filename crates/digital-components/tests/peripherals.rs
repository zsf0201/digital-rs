//! Tests for the peripheral state machines and node adapters in
//! `digital_components::peripherals`.

use digital_components::peripherals::*;
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::{Model, SignalId};
use digital_formats::DigElement;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn signal(model: &mut Model, name: &str, bits: u32) -> SignalId {
    model.new_signal(name, bits)
}

fn drive(model: &mut Model, id: SignalId, value: u64) {
    model.drive(id, value, 0).unwrap();
}

fn high_z(model: &Model, id: SignalId) -> bool {
    model.signals[id].high_z != 0
}

fn wait_until(mut f: impl FnMut() -> bool, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    f()
}

// ---------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------

#[test]
fn char_deleter_matches_java_cases() {
    let cd = CharDeleter::new("test", 4).delete();
    assert_eq!(cd.text(), "tes");
    assert_eq!(cd.pos(), 3);

    let cd = CharDeleter::new("\n\n", 0).delete();
    assert_eq!(cd.text(), "\n");
    assert_eq!(cd.pos(), 0);

    let cd = CharDeleter::new("\ntest\n", 0).delete();
    assert_eq!(cd.text(), "\ntest");
    assert_eq!(cd.pos(), 4);

    let cd = CharDeleter::new("test\n", 0).delete();
    assert_eq!(cd.text(), "test");
    assert_eq!(cd.pos(), 4);

    let cd = CharDeleter::new("test\ntest\n", 0).delete();
    assert_eq!(cd.text(), "test\ntest");
    assert_eq!(cd.pos(), 4);

    let cd = CharDeleter::new("", 0).delete();
    assert_eq!(cd.text(), "");
    assert_eq!(cd.pos(), 0);
}

#[test]
fn console_terminal_limits_stored_characters() {
    let mut console = ConsoleTerminal::new();
    assert!(console.is_empty());
    for i in 0..3000u32 {
        console.add_char((b'a' + (i % 26) as u8) as u16);
    }
    assert_eq!(console.len(), MAX_TERMINAL_STORED);
    assert_eq!(console.text().len(), MAX_TERMINAL_STORED);
    assert_eq!(console.utf16().len(), MAX_TERMINAL_STORED);
}

#[test]
fn terminal_screen_handles_newline_backspace_clear_and_wrap() {
    let mut screen = TerminalScreen::new(5, 3);
    for c in "abcde".chars() {
        screen.add_char(c as u16);
    }
    assert_eq!(screen.text(), "abcde\n");
    assert_eq!(screen.pos(), 0);
    assert_eq!(screen.cursor_line(), 1);
    assert_eq!(screen.cursor_col(), 0);

    screen.add_char(u16::from(b'x'));
    assert_eq!(screen.text(), "abcde\nx");
    assert_eq!(screen.pos(), 1);

    // Backspace removes the last character and restores the column.
    screen.add_char(8);
    assert_eq!(screen.text(), "abcde\n");
    assert_eq!(screen.pos(), 0);

    // Backspace over a line feed recomputes the column of the previous line.
    let mut screen = TerminalScreen::new(10, 3);
    for c in "ab\ncd".chars() {
        screen.add_char(c as u16);
    }
    screen.add_char(8);
    assert_eq!(screen.text(), "ab\nc");
    assert_eq!(screen.pos(), 1);
    screen.add_char(8);
    assert_eq!(screen.text(), "ab\n");
    assert_eq!(screen.pos(), 0);
    screen.add_char(8);
    assert_eq!(screen.text(), "ab");
    assert_eq!(screen.pos(), 2);

    // CR and LF both start a new line; form feed clears the screen.
    screen.add_char(13);
    assert_eq!(screen.text(), "ab\n");
    screen.add_char(10);
    assert_eq!(screen.text(), "ab\n\n");
    screen.add_char(12);
    assert_eq!(screen.text(), "");
    assert_eq!(screen.pos(), 0);
    assert_eq!(screen.cursor_line(), 0);
}

#[test]
fn terminal_node_writes_on_rising_clock_when_enabled() {
    let mut model = Model::new();
    let data = signal(&mut model, "D", 16);
    let clk = signal(&mut model, "C", 1);
    let en = signal(&mut model, "en", 1);
    let (node, handle) = TerminalNode::screen(data, clk, en, 20, 4);
    model.add_node(&[clk, en], Box::new(node));
    model.init_noise(false);

    drive(&mut model, en, 1);
    drive(&mut model, data, u64::from(b'H'));
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "H");

    // Falling edge and data changes while the clock is low do nothing.
    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, data, u64::from(b'X'));
    model.do_step();
    assert_eq!(handle.text(), "H");

    drive(&mut model, data, u64::from(b'i'));
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "Hi");

    // Disabled clock edges are ignored.
    drive(&mut model, clk, 0);
    drive(&mut model, en, 0);
    model.do_step();
    drive(&mut model, data, u64::from(b'!'));
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "Hi");

    // A zero data value is not written (Java `if (value != 0)`).
    drive(&mut model, clk, 0);
    drive(&mut model, en, 1);
    model.do_step();
    drive(&mut model, data, 0);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "Hi");

    // UTF-16 code units are passed through.
    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, data, 0x20AC);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "Hi€");
}

#[test]
fn terminal_console_mode_and_handle_clear() {
    let mut model = Model::new();
    let data = signal(&mut model, "D", 8);
    let clk = signal(&mut model, "C", 1);
    let en = signal(&mut model, "en", 1);
    let (node, handle) = TerminalNode::console(data, clk, en);
    model.add_node(&[clk, en], Box::new(node));
    model.init_noise(false);
    drive(&mut model, en, 1);
    drive(&mut model, data, u64::from(b'A'));
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.text(), "A");
    assert!(handle.console().is_some());
    assert!(handle.screen().is_none());
    handle.clear();
    assert_eq!(handle.text(), "");
}

// ---------------------------------------------------------------------------
// Keyboard
// ---------------------------------------------------------------------------

#[test]
fn keyboard_queue_handles_utf16_and_clear() {
    let mut queue = KeyboardQueue::new();
    assert!(queue.is_empty());
    assert_eq!(queue.get_char(), 0);
    queue.push_str("A€");
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.get_char(), u16::from(b'A'));
    queue.delete_first_char();
    assert_eq!(queue.get_char(), 0x20AC);
    queue.delete_first_char();
    assert!(queue.is_empty());
    assert_eq!(queue.get_char(), 0);

    // Surrogate pairs are stored as two UTF-16 code units.
    queue.push_str("😀");
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.iter().collect::<Vec<_>>(), vec![0xD83D, 0xDE00]);
    queue.clear();
    assert!(queue.is_empty());
}

#[test]
fn keyboard_state_machine_rising_edge_and_enable() {
    let mut kb = Keyboard::new();
    kb.queue_mut().push_str("ab");

    kb.read_inputs(false, true, false);
    let out = kb.outputs();
    assert_eq!(out.data, Some(u16::from(b'a')));
    assert!(out.available);

    // Rising edge with enable high removes the oldest character.
    kb.read_inputs(true, true, false);
    let out = kb.outputs();
    assert_eq!(out.data, Some(u16::from(b'b')));
    assert!(out.available);

    // Holding the clock high does not remove another character.
    kb.read_inputs(true, true, false);
    assert_eq!(kb.outputs().data, Some(u16::from(b'b')));

    // Disabled: data is high-Z but availability still reflects the queue.
    kb.read_inputs(true, false, false);
    let out = kb.outputs();
    assert_eq!(out.data, None);
    assert!(out.available);

    // A rising edge while disabled does not dequeue.
    kb.read_inputs(false, false, false);
    kb.read_inputs(true, false, false);
    assert_eq!(kb.queue().get_char(), u16::from(b'b'));

    // Enabled rising edge removes the last character.
    kb.read_inputs(false, true, false);
    kb.read_inputs(true, true, false);
    let out = kb.outputs();
    assert_eq!(out.data, Some(0));
    assert!(!out.available);

    // Clear empties the queue.
    kb.queue_mut().push_str("xyz");
    kb.read_inputs(false, true, true);
    assert!(kb.queue().is_empty());
}

#[test]
fn keyboard_node_outputs_data_avail_and_high_z() {
    let mut model = Model::new();
    let clk = signal(&mut model, "C", 1);
    let en = signal(&mut model, "en", 1);
    let clr = signal(&mut model, "clr", 1);
    let data = signal(&mut model, "D", 16);
    let avail = signal(&mut model, "av", 1);
    let (node, handle) = KeyboardNode::new(clk, en, Some(clr), data, avail);
    model.add_node(&[clk, en, clr], Box::new(node));
    handle.push_str("A€");
    model.init_noise(false);

    drive(&mut model, en, 1);
    model.do_step();
    assert_eq!(model.signals[data].value, u64::from(b'A'));
    assert_eq!(model.signals[avail].value, 1);
    assert!(!high_z(&model, data));

    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(model.signals[data].value, 0x20AC);
    assert_eq!(model.signals[avail].value, 1);

    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(model.signals[data].value, 0);
    assert_eq!(model.signals[avail].value, 0);

    // Disabled output is high-Z.
    drive(&mut model, clk, 0);
    drive(&mut model, en, 0);
    model.do_step();
    assert!(high_z(&model, data));

    // clr clears the queue and forces data/avail to zero.
    handle.push_str("Z");
    drive(&mut model, en, 1);
    drive(&mut model, clr, 1);
    model.do_step();
    assert_eq!(model.signals[data].value, 0);
    assert_eq!(model.signals[avail].value, 0);
    assert!(handle.is_empty());
}

// ---------------------------------------------------------------------------
// VGA
// ---------------------------------------------------------------------------

#[test]
fn vga_sync_detector_matches_java_test() {
    struct Case {
        high: usize,
        low: usize,
        neg: bool,
        sync: i32,
        rising: bool,
        falling: bool,
    }
    let cases = [
        Case {
            high: 100,
            low: 10,
            neg: true,
            sync: 10,
            rising: true,
            falling: false,
        },
        Case {
            high: 10,
            low: 100,
            neg: false,
            sync: 10,
            rising: false,
            falling: true,
        },
    ];
    for c in cases {
        let mut sd = SyncDetector::new();
        let mut rising_edge = false;
        let mut falling_edge = false;
        for _ in 0..3 {
            rising_edge = sd.add(true);
            for _ in 0..c.high - 1 {
                sd.add(true);
            }
            falling_edge = sd.add(false);
            for _ in 0..c.low - 1 {
                sd.add(false);
            }
        }
        assert_eq!(sd.is_neg_polarity(), c.neg);
        assert_eq!(sd.sync_pulse(), c.sync);
        assert_eq!(rising_edge, c.rising);
        assert_eq!(falling_edge, c.falling);
    }
}

#[test]
fn vga_decodes_640x480_frame() {
    let mode = VGA_MODES
        .iter()
        .find(|m| m.h_display == 640 && m.v_display == 480 && m.refresh == 60 && m.v_sync == 2)
        .expect("640x480@60 mode");
    let total_w = mode.h_display + mode.h_front_porch + mode.h_sync + mode.h_back_porch;
    let total_h = mode.v_display + mode.v_front_porch + mode.v_sync + mode.v_back_porch;
    let h_sync_start = mode.h_display + mode.h_front_porch;
    let h_sync_end = h_sync_start + mode.h_sync;
    let v_sync_start = mode.v_display + mode.v_front_porch;
    let v_sync_end = v_sync_start + mode.v_sync;

    let mut vga = Vga::new(3);
    for _frame in 0..6 {
        for y in 0..total_h {
            for x in 0..total_w {
                let h = !(h_sync_start..h_sync_end).contains(&x);
                let v = !(v_sync_start..v_sync_end).contains(&y);
                // 3-bit red = 7 -> full red.
                vga.read_inputs(7, 0, 0, h, v, true).unwrap();
                vga.read_inputs(7, 0, 0, h, v, false).unwrap();
            }
        }
    }

    assert_eq!(vga.mode_name().as_deref(), Some("640x480x60Hz, 25.175MHz"));
    let fb = vga.frame_buffer().expect("frame buffer");
    assert_eq!((fb.width(), fb.height()), (640, 480));
    assert_eq!(fb.get(0, 0), Some(Rgb::RED.to_rgb24()));
    assert_eq!(fb.get(639, 479), Some(Rgb::RED.to_rgb24()));
    assert_eq!(fb.get(320, 240), Some(Rgb::RED.to_rgb24()));
    assert_eq!(fb.to_rgba8().len(), 640 * 480 * 4);
    assert_eq!(&fb.to_rgba8()[0..4], &[255, 0, 0, 255]);
}

#[test]
fn vga_reports_unknown_mode() {
    let mut vga = Vga::new(1);
    // 100x10 timing is not in the mode table.
    for _frame in 0..12 {
        for y in 0..10 {
            for x in 0..100 {
                let h = !(90..95).contains(&x);
                let v = !(9..10).contains(&y);
                let res = vga
                    .read_inputs(1, 0, 0, h, v, true)
                    .and_then(|_| vga.read_inputs(1, 0, 0, h, v, false));
                if let Err(e) = res {
                    assert!(e.message.contains("VGA mode not detected"), "{}", e.message);
                    return;
                }
            }
        }
    }
    panic!("expected unknown VGA mode error");
}

#[test]
fn vga_node_updates_shared_state() {
    let mut model = Model::new();
    let r = signal(&mut model, "R", 1);
    let g = signal(&mut model, "G", 1);
    let b = signal(&mut model, "B", 1);
    let h = signal(&mut model, "H", 1);
    let v = signal(&mut model, "V", 1);
    let clk = signal(&mut model, "C", 1);
    let (node, handle) = VgaNode::new(r, g, b, h, v, clk, 1);
    model.add_node(&[clk], Box::new(node));
    model.init_noise(false);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().x_pos(), 1);
    drive(&mut model, clk, 0);
    model.do_step();
    assert_eq!(handle.lock().unwrap().x_pos(), 1);
}

// ---------------------------------------------------------------------------
// GraphicCard
// ---------------------------------------------------------------------------

#[test]
fn graphic_card_palette_and_color_depths() {
    assert_eq!(palette_color(0), Rgb::WHITE);
    assert_eq!(palette_color(1), Rgb::BLACK);
    assert_eq!(palette_color(2), Rgb::RED);
    assert_eq!(palette_color(3), Rgb::GREEN);
    assert_eq!(palette_color(4), Rgb::BLUE);
    assert_eq!(palette_color(5), Rgb::YELLOW);
    assert_eq!(palette_color(6), Rgb::CYAN);
    assert_eq!(palette_color(7), Rgb::MAGENTA);
    assert_eq!(palette_color(8), Rgb::ORANGE);
    assert_eq!(palette_color(9), Rgb::PINK);
    assert_eq!(palette_color(10), Rgb::BLACK);

    // Grayscale ramp 32..63: 32 is white, 63 is black.
    assert_eq!(palette_color(32), Rgb::WHITE);
    assert_eq!(palette_color(63), Rgb::BLACK);
    assert_eq!(palette_color(33), Rgb::gray(255 - 8));

    // 4x4x4 colour cube 64..127.
    assert_eq!(palette_color(64), Rgb::BLACK);
    assert_eq!(palette_color(65), Rgb::new(0, 0, 85));
    assert_eq!(palette_color(127), Rgb::WHITE);
    assert_eq!(palette_color(64 + 16 * 3), Rgb::new(255, 0, 0));

    // High colour from 0x8000.
    assert_eq!(palette_color(0x8000), Rgb::BLACK);
    assert_eq!(palette_color(0xFFFF), Rgb::WHITE);
    assert_eq!(palette_color(0x8421), Rgb::new(8, 8, 8));
    assert_eq!(palette_color(0x7C00), Rgb::BLACK);
    assert_eq!(palette_color(0xFC00), Rgb::new(255, 0, 0));

    // 1 bit.
    assert_eq!(decode_pixel(0, 1), Rgb::WHITE);
    assert_eq!(decode_pixel(1, 1), Rgb::BLACK);
    // 4 bit.
    assert_eq!(decode_pixel(2, 4), Rgb::RED);
    assert_eq!(decode_pixel(15, 4), Rgb::BLACK);
    // 8 bit.
    assert_eq!(decode_pixel(32, 8), Rgb::WHITE);
    assert_eq!(decode_pixel(63, 8), Rgb::BLACK);
    assert_eq!(decode_pixel(65, 8), Rgb::new(0, 0, 85));
    assert_eq!(decode_pixel(128, 8), Rgb::BLACK);
    // 16 bit: palette below 0x8000, high colour above.
    assert_eq!(decode_pixel(0x7C00, 16), Rgb::BLACK);
    assert_eq!(decode_pixel(0x8000, 16), Rgb::BLACK);
    assert_eq!(decode_pixel(0xFFFF, 16), Rgb::WHITE);
    assert_eq!(decode_pixel(0x8421, 16), Rgb::new(8, 8, 8));
    // 15 bit high colour: 5-5-5 directly.
    assert_eq!(decode_pixel(0x7C00, 15), Rgb::RED);
    assert_eq!(decode_pixel(0x03E0, 15), Rgb::GREEN);
    assert_eq!(decode_pixel(0x001F, 15), Rgb::BLUE);
    assert_eq!(decode_pixel(0x7FFF, 15), Rgb::WHITE);
    assert_eq!(decode_pixel(0x0000, 15), Rgb::BLACK);

    assert_eq!(ColorDepth::from_bits(1), ColorDepth::Mono1);
    assert_eq!(ColorDepth::from_bits(4), ColorDepth::Palette4);
    assert_eq!(ColorDepth::from_bits(8), ColorDepth::Palette8);
    assert_eq!(ColorDepth::from_bits(15), ColorDepth::HighColor15);
    assert_eq!(ColorDepth::from_bits(16), ColorDepth::Rgb16);
    assert_eq!(ColorDepth::from_bits(7), ColorDepth::Palette(7));
    assert_eq!(ColorDepth::Palette(7).bits(), 7);
}

#[test]
fn graphic_card_ram_banks_and_frames() {
    let mut card = GraphicCard::new(4, 2, 8);
    assert_eq!(card.size(), 16);
    assert_eq!(card.addr_bits(), 4);
    assert_eq!(card.output(), None);

    // Write red (2) to bank 0, address 3.
    card.read_inputs(3, true, true, false, false, 2);
    assert_eq!(card.word(3), 2);
    assert_eq!(card.last_graphic_bank(), Some(false));
    assert_eq!(card.graphic_update_count(), 1);
    assert_eq!(card.output(), None);

    // Read it back with ld high.
    card.read_inputs(3, false, false, true, false, 0);
    assert_eq!(card.output(), Some(2));
    assert_eq!(card.pixel(3, 0, false), Rgb::RED);
    assert_eq!(card.pixel(3, 0, true), Rgb::WHITE);

    // Switching the visible bank marks a graphic update.
    card.read_inputs(3, false, false, false, true, 0);
    assert_eq!(card.last_graphic_bank(), Some(true));
    assert_eq!(card.graphic_update_count(), 2);
    assert_eq!(card.output(), None);

    // Write green (3) to bank 1, address 8 + 3 = 11.
    card.read_inputs(11, true, true, false, true, 3);
    assert_eq!(card.word(11), 3);
    assert_eq!(card.pixel(3, 0, true), Rgb::GREEN);
    assert_eq!(card.pixel(3, 0, false), Rgb::RED);

    let frame = card.frame(false);
    assert_eq!(frame.len(), 8);
    assert_eq!(frame[3], Rgb::RED);
    assert_eq!(frame[0], Rgb::WHITE);
    let rgb24 = card.frame_rgb24(true);
    assert_eq!(rgb24[3], Rgb::GREEN.to_rgb24());

    // DataField growth beyond the initial size.
    card.set_word(100, 5);
    assert_eq!(card.word(100), 5);
    assert!(card.memory().len() >= 101);
}

#[test]
fn graphic_card_node_reads_and_writes() {
    let mut model = Model::new();
    let addr = signal(&mut model, "A", 3);
    let str_in = signal(&mut model, "str", 1);
    let clk = signal(&mut model, "C", 1);
    let ld = signal(&mut model, "ld", 1);
    let bank = signal(&mut model, "B", 1);
    let data_in = signal(&mut model, "D_in", 8);
    let out = signal(&mut model, "D", 8);
    let (node, handle) = GraphicCardNode::new(addr, str_in, clk, ld, bank, data_in, out, 2, 2, 8);
    model.add_node(&[addr, str_in, clk, ld, bank, data_in], Box::new(node));
    model.init_noise(false);

    drive(&mut model, addr, 1);
    drive(&mut model, data_in, 2);
    drive(&mut model, str_in, 1);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().word(1), 2);

    drive(&mut model, clk, 0);
    drive(&mut model, str_in, 0);
    drive(&mut model, ld, 1);
    model.do_step();
    assert_eq!(model.signals[out].value, 2);
    assert!(!high_z(&model, out));
    assert_eq!(handle.lock().unwrap().pixel(1, 0, false), Rgb::RED);

    drive(&mut model, ld, 0);
    model.do_step();
    assert!(high_z(&model, out));
}

// ---------------------------------------------------------------------------
// LED matrix
// ---------------------------------------------------------------------------

#[test]
fn led_matrix_multiplexing_and_persistence() {
    let mut matrix = LedMatrix::new(8, 3, Rgb::GREEN, false);
    assert_eq!(matrix.width(), 8);
    assert_eq!(matrix.height(), 8);
    assert!(matrix.update(0b101, 2));
    assert_eq!(matrix.last_col(), Some(2));
    assert!(matrix.is_lit(2, 0));
    assert!(!matrix.is_lit(2, 1));
    assert!(matrix.is_lit(2, 2));
    // Without persistence only the most recent column is visible.
    assert!(!matrix.is_lit(1, 0));
    assert_eq!(matrix.pixel(2, 0), Rgb::GREEN);
    assert_eq!(matrix.pixel(2, 1), Rgb::BLACK);
    // Non-persistent mode always updates the selected column.
    assert!(matrix.update(0b101, 2));
    assert!(matrix.update(0, 2));
    assert!(!matrix.is_lit(2, 0));
    // Out-of-range column is ignored.
    assert!(!matrix.update(1, 8));
    assert_eq!(matrix.frame().len(), 64);

    let mut persist = LedMatrix::new(8, 3, Rgb::RED, true);
    assert!(persist.update(1, 0));
    assert!(persist.update(2, 1));
    assert!(persist.is_lit(0, 0));
    assert!(persist.is_lit(1, 1));
    // Persistence skips unchanged writes.
    assert!(!persist.update(1, 0));
    assert!(!persist.update(2, 1));
    assert_eq!(persist.last_col(), Some(1));
}

#[test]
fn led_matrix_node_updates_shared_state() {
    let mut model = Model::new();
    let row = signal(&mut model, "r-data", 8);
    let col = signal(&mut model, "c-addr", 3);
    let (node, handle) = LedMatrixNode::new(row, col, 8, 3, Rgb::GREEN, false);
    model.add_node(&[row, col], Box::new(node));
    model.init_noise(false);
    drive(&mut model, row, 0b11);
    drive(&mut model, col, 1);
    model.do_step();
    let matrix = handle.lock().unwrap();
    assert_eq!(matrix.data()[1], 0b11);
    assert!(matrix.is_lit(1, 0));
    assert!(matrix.is_lit(1, 1));
    assert!(!matrix.is_lit(1, 2));
}

// ---------------------------------------------------------------------------
// Telnet
// ---------------------------------------------------------------------------

#[test]
fn byte_ring_buffer_wraps_and_deletes() {
    let mut buf = ByteRingBuffer::new(4);
    assert!(buf.is_empty());
    assert_eq!(buf.peek(), None);
    for v in 1..=5u8 {
        buf.put(v);
    }
    assert_eq!(buf.len(), 4);
    assert_eq!(buf.peek(), Some(1));
    buf.delete();
    buf.delete();
    assert_eq!(buf.peek(), Some(3));
    buf.put(5);
    buf.put(6);
    assert_eq!(buf.len(), 4);
    assert_eq!(buf.peek(), Some(3));
    buf.delete();
    assert_eq!(buf.peek(), Some(4));
    buf.delete();
    assert_eq!(buf.peek(), Some(5));
    buf.delete();
    assert_eq!(buf.peek(), Some(6));
    buf.delete();
    assert_eq!(buf.peek(), None);
    buf.put(7);
    buf.delete_all();
    assert!(!buf.has_data());
    assert_eq!(buf.peek(), None);
}

#[test]
fn telnet_server_accepts_client_and_exchanges_bytes() {
    let server = TelnetServer::bind(0).unwrap();
    let port = server.port();
    assert_ne!(port, 0);
    assert!(server.is_alive());

    // No client: sending is a no-op and the simulation is unaffected.
    server.send(b'X');
    assert!(!server.has_data());

    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client.write_all(b"AB").unwrap();
    assert!(wait_until(
        || server.buffered_len() == 2,
        Duration::from_secs(2)
    ));
    assert_eq!(server.peek(), Some(b'A'));
    server.delete_oldest();
    assert_eq!(server.peek(), Some(b'B'));
    server.delete_oldest();
    assert_eq!(server.peek(), None);
    assert!(!server.has_data());

    server.send(b'Z');
    let mut byte = [0u8; 1];
    client.read_exact(&mut byte).unwrap();
    assert_eq!(byte[0], b'Z');

    server.shutdown();
    assert!(!server.is_alive());
}

#[test]
fn telnet_server_handles_telnet_escape_sequences() {
    let server = TelnetServer::bind(0).unwrap();
    server.set_telnet_escape(true);
    let port = server.port();
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    // IAC WILL SGA + IAC WILL ECHO greeting.
    let mut greeting = [0u8; 6];
    client.read_exact(&mut greeting).unwrap();
    assert_eq!(greeting, [255, 251, 3, 255, 251, 1]);

    // IAC WILL SGA, 'H', IAC WILL ECHO, 'i' -> only "Hi" is buffered.
    client
        .write_all(&[255, 251, 3, b'H', 255, 251, 1, b'i'])
        .unwrap();
    assert!(wait_until(
        || server.buffered_len() == 2,
        Duration::from_secs(2)
    ));
    assert_eq!(server.peek(), Some(b'H'));
    server.delete_oldest();
    assert_eq!(server.peek(), Some(b'i'));
    server.shutdown();
}

#[test]
fn telnet_server_reports_port_in_use() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    match TelnetServer::bind(port) {
        Err(TelnetError::PortInUse(p)) => assert_eq!(p, port),
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("expected port in use error"),
    }
    drop(listener);
}

#[test]
fn telnet_node_simulates_without_client_and_with_client() {
    let server = TelnetServer::bind(0).unwrap();
    let port = server.port();
    let mut model = Model::new();
    let data_in = signal(&mut model, "in", 8);
    let clk = signal(&mut model, "C", 1);
    let wr = signal(&mut model, "wr", 1);
    let rd = signal(&mut model, "rd", 1);
    let out = signal(&mut model, "out", 8);
    let avail = signal(&mut model, "av", 1);
    let node = TelnetNode::new(data_in, clk, wr, rd, out, avail, server.clone());
    model.add_node(&[clk, rd], Box::new(node));
    model.init_noise(false);

    // No client: read enable outputs 0xFF (Java -1 masked to 8 bits), av = 0.
    drive(&mut model, rd, 1);
    model.do_step();
    assert_eq!(model.signals[out].value, 0xFF);
    assert_eq!(model.signals[avail].value, 0);
    drive(&mut model, rd, 0);
    model.do_step();
    assert!(high_z(&model, out));

    // Client sends "Hi".
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client.write_all(b"Hi").unwrap();
    assert!(wait_until(
        || server.buffered_len() == 2,
        Duration::from_secs(2)
    ));

    drive(&mut model, rd, 1);
    model.do_step();
    assert_eq!(model.signals[avail].value, 1);
    assert_eq!(model.signals[out].value, u64::from(b'H'));

    // Rising clock with rd high consumes the oldest byte.
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(model.signals[out].value, u64::from(b'i'));
    assert_eq!(model.signals[avail].value, 1);
    drive(&mut model, clk, 0);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(model.signals[avail].value, 0);
    assert_eq!(model.signals[out].value, 0xFF);

    // Write a byte to the client.
    drive(&mut model, clk, 0);
    drive(&mut model, rd, 0);
    drive(&mut model, data_in, u64::from(b'Q'));
    drive(&mut model, wr, 1);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    let mut byte = [0u8; 1];
    client.read_exact(&mut byte).unwrap();
    assert_eq!(byte[0], b'Q');
    server.shutdown();
}

#[test]
fn server_holder_reuses_live_servers() {
    let holder = ServerHolder::global();
    let s1 = holder.get_server(0).unwrap();
    let s2 = holder.get_server(0).unwrap();
    assert!(Arc::ptr_eq(&s1, &s2));
    assert!(holder.ports().contains(&0));
    holder.release(0);
    assert!(!holder.ports().contains(&0));
    holder.clear();
}

// ---------------------------------------------------------------------------
// MIDI
// ---------------------------------------------------------------------------

#[test]
fn midi_config_validates_channel() {
    assert!(matches!(
        MidiConfig::new(0, "", false),
        Err(MidiError::InvalidChannel(0))
    ));
    assert!(matches!(
        MidiConfig::new(17, "", false),
        Err(MidiError::InvalidChannel(17))
    ));
    let cfg = MidiConfig::new(16, "Piano", true).unwrap();
    assert_eq!(cfg.channel_index(), 15);
    assert_eq!(cfg.instrument, "Piano");
    assert!(cfg.prog_change);
}

#[test]
fn midi_state_machine_emits_events_and_degrades_gracefully() {
    let mut backend = NullMidiBackend::new();
    assert!(!backend.is_available());
    let mut midi = Midi::new(MidiConfig::new(2, "", false).unwrap()).unwrap();

    midi.read_inputs(60, 100, true, false, true, true, &mut backend);
    assert_eq!(
        midi.events(),
        &[MidiEvent::NoteOn {
            channel: 2,
            note: 60,
            velocity: 100
        }]
    );
    assert_eq!(backend.events(), midi.events());

    // Holding the clock high does not retrigger.
    midi.read_inputs(60, 100, true, false, true, true, &mut backend);
    assert_eq!(midi.events().len(), 1);

    // Falling edge, then rising edge with OnOff low -> note off.
    midi.read_inputs(60, 100, false, false, true, false, &mut backend);
    midi.read_inputs(60, 100, false, false, true, true, &mut backend);
    assert_eq!(
        midi.events()[1],
        MidiEvent::NoteOff {
            channel: 2,
            note: 60
        }
    );

    // Disabled: no event.
    midi.read_inputs(60, 100, true, false, false, false, &mut backend);
    midi.read_inputs(60, 100, true, false, false, true, &mut backend);
    assert_eq!(midi.events().len(), 2);

    // Program change mode.
    let mut backend = NullMidiBackend::recording();
    let mut midi = Midi::new(MidiConfig::new(1, "", true).unwrap()).unwrap();
    midi.read_inputs(5, 0, true, true, true, true, &mut backend);
    assert_eq!(
        midi.events(),
        &[MidiEvent::ProgramChange {
            channel: 1,
            program: 5
        }]
    );
    midi.read_inputs(5, 0, true, false, true, false, &mut backend);
    midi.read_inputs(64, 90, true, false, true, true, &mut backend);
    assert_eq!(
        midi.events()[1],
        MidiEvent::NoteOn {
            channel: 1,
            note: 64,
            velocity: 90
        }
    );
    assert!(backend.is_available());
}

#[test]
fn midi_node_records_events_without_device() {
    let mut model = Model::new();
    let note = signal(&mut model, "N", 7);
    let volume = signal(&mut model, "V", 7);
    let on_off = signal(&mut model, "OnOff", 1);
    let en = signal(&mut model, "en", 1);
    let clk = signal(&mut model, "C", 1);
    let config = MidiConfig::new(1, "", false).unwrap();
    let (node, log) = MidiNode::null(config, note, volume, on_off, None, en, clk).unwrap();
    assert!(!node.is_available());
    model.add_node(&[clk], Box::new(node));
    model.init_noise(false);

    drive(&mut model, note, 60);
    drive(&mut model, volume, 80);
    drive(&mut model, on_off, 1);
    drive(&mut model, en, 1);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(
        *log.lock().unwrap(),
        vec![MidiEvent::NoteOn {
            channel: 1,
            note: 60,
            velocity: 80
        }]
    );

    drive(&mut model, clk, 0);
    drive(&mut model, on_off, 0);
    model.do_step();
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(
        log.lock().unwrap()[1],
        MidiEvent::NoteOff {
            channel: 1,
            note: 60
        }
    );
}

#[test]
fn midi_node_program_change_input() {
    let mut model = Model::new();
    let note = signal(&mut model, "N", 7);
    let volume = signal(&mut model, "V", 7);
    let on_off = signal(&mut model, "OnOff", 1);
    let pc = signal(&mut model, "PC", 1);
    let en = signal(&mut model, "en", 1);
    let clk = signal(&mut model, "C", 1);
    let config = MidiConfig::new(3, "", true).unwrap();
    let (node, log) = MidiNode::null(config, note, volume, on_off, Some(pc), en, clk).unwrap();
    model.add_node(&[clk], Box::new(node));
    model.init_noise(false);

    drive(&mut model, note, 7);
    drive(&mut model, pc, 1);
    drive(&mut model, en, 1);
    drive(&mut model, clk, 1);
    model.do_step();
    assert_eq!(
        *log.lock().unwrap(),
        vec![MidiEvent::ProgramChange {
            channel: 3,
            program: 7
        }]
    );
}

// ---------------------------------------------------------------------------
// Rotary encoder
// ---------------------------------------------------------------------------

#[test]
fn rot_encoder_gray_code_and_button() {
    let mut enc = RotEncoder::new();
    assert_eq!(enc.outputs(), (false, false));
    let expected = [
        (false, false),
        (false, true),
        (true, true),
        (true, false),
        (false, false),
    ];
    for (state, out) in expected.iter().enumerate() {
        enc.set_state(state as i32);
        assert_eq!(enc.outputs(), *out, "state {state}");
    }
    enc.set_state(0);
    enc.rotate(1);
    assert_eq!(enc.state(), 1);
    enc.rotate(-2);
    assert_eq!(enc.state(), -1);
    enc.set_state(8);
    assert!((enc.angle_degrees() - 90.0).abs() < 1e-9);
    assert!((enc.angle_radians() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

    assert!(!enc.button_pressed());
    enc.press();
    assert!(enc.button_pressed());
    enc.release();
    assert!(!enc.button_pressed());
}

#[test]
fn quadrature_decoder_tracks_direction() {
    let mut dec = QuadratureDecoder::new();
    let forward = [
        (false, false),
        (false, true),
        (true, true),
        (true, false),
        (false, false),
    ];
    assert_eq!(dec.update(forward[0].0, forward[0].1), None);
    for &(a, b) in &forward[1..] {
        assert_eq!(dec.update(a, b), Some(1));
    }
    assert_eq!(dec.position(), 4);

    let reverse = [
        (false, false),
        (true, false),
        (true, true),
        (false, true),
        (false, false),
    ];
    for &(a, b) in &reverse[1..] {
        assert_eq!(dec.update(a, b), Some(-1));
    }
    assert_eq!(dec.position(), 0);

    // Same state and invalid two-bit jumps are ignored.
    assert_eq!(dec.update(false, false), None);
    assert_eq!(dec.update(true, true), None);
    assert_eq!(dec.position(), 0);
    dec.reset();
    assert_eq!(dec.position(), 0);
}

#[test]
fn rot_encoder_node_publishes_outputs() {
    let mut model = Model::new();
    let a = signal(&mut model, "A", 1);
    let b = signal(&mut model, "B", 1);
    let button = signal(&mut model, "btn", 1);
    let notify = signal(&mut model, "notify", 1);
    let (node, handle) = RotEncoderNode::new(a, b, Some(button));
    model.add_node(&[notify], Box::new(node));
    model.init_noise(false);
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 0));
    assert_eq!(model.signals[button].value, 0);

    handle.rotate(1);
    drive(&mut model, notify, 1);
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 1));

    handle.press();
    drive(&mut model, notify, 0);
    model.do_step();
    assert_eq!(model.signals[button].value, 1);

    handle.rotate(1);
    drive(&mut model, notify, 1);
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (1, 1));
    assert!((handle.angle_degrees() - 22.5).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// Stepper motors
// ---------------------------------------------------------------------------

fn unipolar_phases(state: u8) -> [BitValue; 4] {
    [
        BitValue::new(state & 1 != 0, false),
        BitValue::new(state & 2 != 0, false),
        BitValue::new(state & 4 != 0, false),
        BitValue::new(state & 8 != 0, false),
    ]
}

#[test]
fn stepper_unipolar_wave_full_and_half_step() {
    // Wave drive: 1 -> 2 -> 4 -> 8 -> 1.
    let mut motor = StepperMotorUnipolar::new(false);
    let mut positions = Vec::new();
    for state in [1u8, 2, 4, 8, 1] {
        let [p0, p1, p2, p3] = unipolar_phases(state);
        motor.read_inputs(p0, p1, p2, p3, BitValue::low());
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 2, 4, 6, 8]);
    assert!(!motor.is_error());
    assert_eq!(motor.coil_states(), [true, false, false, false]);

    // Full step: 3 -> 6 -> 12 -> 9 -> 3.
    let mut motor = StepperMotorUnipolar::new(false);
    let mut positions = Vec::new();
    for state in [3u8, 6, 12, 9, 3] {
        let [p0, p1, p2, p3] = unipolar_phases(state);
        motor.read_inputs(p0, p1, p2, p3, BitValue::low());
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 2, 4, 6, 8]);

    // Half step: 1 -> 3 -> 2 -> 6 -> 4 -> 12 -> 8 -> 9 -> 1.
    let mut motor = StepperMotorUnipolar::new(false);
    let mut positions = Vec::new();
    for state in [1u8, 3, 2, 6, 4, 12, 8, 9, 1] {
        let [p0, p1, p2, p3] = unipolar_phases(state);
        motor.read_inputs(p0, p1, p2, p3, BitValue::low());
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert!((motor.angle_degrees() - 40.0).abs() < 1e-9);
}

#[test]
fn stepper_unipolar_reverse_and_limit_switches() {
    // Reverse direction: common high, phases inverted (active low).
    let mut motor = StepperMotorUnipolar::new(false);
    let mut positions = Vec::new();
    for state in [1u8, 2, 4, 8, 1] {
        let [p0, p1, p2, p3] = unipolar_phases(state);
        motor.read_inputs(
            BitValue::new(!p0.value, false),
            BitValue::new(!p1.value, false),
            BitValue::new(!p2.value, false),
            BitValue::new(!p3.value, false),
            BitValue::high(),
        );
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 70, 68, 66, 64]);

    // Limit switches at 0 and 180 degrees.
    let mut state = StepperMotorState::new(false);
    assert_eq!(state.outputs(), (true, false));
    state.step(1, false);
    state.step(2, false);
    assert_eq!(state.pos(), 2);
    assert_eq!(state.outputs(), (false, false));

    // Move to 180 degrees with full steps (18 transitions of +2).
    let mut state = StepperMotorState::new(false);
    let seq = [3u8, 6, 12, 9];
    state.step(3, false);
    for i in 0..18 {
        state.step(seq[(i + 1) % 4], false);
    }
    assert_eq!(state.pos(), 36);
    assert_eq!(state.outputs(), (false, true));

    // Inverted outputs flip both switches.
    let state = StepperMotorState::new(true);
    assert_eq!(state.outputs(), (false, true));
}

#[test]
fn stepper_unipolar_error_detection_and_high_z() {
    let mut motor = StepperMotorUnipolar::new(false);
    let [p0, p1, p2, p3] = unipolar_phases(1);
    motor.read_inputs(p0, p1, p2, p3, BitValue::low());
    assert!(!motor.is_error());
    // Repeating the same valid state is a sequence error.
    motor.read_inputs(p0, p1, p2, p3, BitValue::low());
    assert!(motor.is_error());
    assert_eq!(motor.state().sequence_error(), 8);
    // Invalid state 5 sets state_error and keeps the last valid state.
    let [p0, p1, p2, p3] = unipolar_phases(5);
    motor.read_inputs(p0, p1, p2, p3, BitValue::low());
    assert!(motor.state().state_error());
    assert_eq!(motor.state().last_state(), 1);
    // High-Z common disables all coils.
    motor.read_inputs(p0, p1, p2, p3, BitValue::high_z());
    assert_eq!(motor.coil_state_bits(), 0);
    assert_eq!(motor.coil_states(), [false; 4]);
}

#[test]
fn stepper_bipolar_coils_and_steps() {
    let mut motor = StepperMotorBipolar::new(false);
    let mut positions = Vec::new();
    // Full step: A+ -> B+ -> A- -> B- -> A+.
    let seq = [
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
            BitValue::high(),
        ),
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
        ),
    ];
    for (ap, am, bp, bm) in seq {
        motor.read_inputs(ap, am, bp, bm);
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 2, 4, 6, 8]);
    assert_eq!(motor.coil_state(), CoilState { a: 1, b: 0 });
    assert_eq!(motor.coil_state_bits(), 4);

    // Half step: A+ -> A+B+ -> B+ -> B+A- -> A- -> A-B- -> B- -> B-A+.
    let mut motor = StepperMotorBipolar::new(false);
    let mut positions = Vec::new();
    let seq = [
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
        ),
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::high(),
            BitValue::high(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
        ),
        (
            BitValue::low(),
            BitValue::high(),
            BitValue::low(),
            BitValue::high(),
        ),
        (
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
            BitValue::high(),
        ),
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
            BitValue::high(),
        ),
        (
            BitValue::high(),
            BitValue::low(),
            BitValue::low(),
            BitValue::low(),
        ),
    ];
    for (ap, am, bp, bm) in seq {
        motor.read_inputs(ap, am, bp, bm);
        positions.push(motor.pos());
    }
    assert_eq!(positions, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);

    // High-Z and equal coil inputs yield no current.
    let mut motor = StepperMotorBipolar::new(false);
    motor.read_inputs(
        BitValue::high_z(),
        BitValue::low(),
        BitValue::high(),
        BitValue::high(),
    );
    assert_eq!(motor.coil_state(), CoilState { a: 0, b: 0 });
    assert_eq!(motor.coil_state_bits(), 0);
}

#[test]
fn stepper_nodes_drive_shared_state() {
    let mut model = Model::new();
    let p0 = signal(&mut model, "P0", 1);
    let p1 = signal(&mut model, "P1", 1);
    let p2 = signal(&mut model, "P2", 1);
    let p3 = signal(&mut model, "P3", 1);
    let com = signal(&mut model, "com", 1);
    let s0 = signal(&mut model, "S0", 1);
    let s1 = signal(&mut model, "S1", 1);
    let (node, handle) = StepperMotorUnipolarNode::new(p0, p1, p2, p3, com, s0, s1, false);
    model.add_node(&[p0, p1, p2, p3, com], Box::new(node));
    model.init_noise(false);
    assert_eq!(model.signals[s0].value, 1);
    assert_eq!(model.signals[s1].value, 0);

    drive(&mut model, p0, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 0);
    drive(&mut model, p0, 0);
    drive(&mut model, p1, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 2);
    assert_eq!(model.signals[s0].value, 0);
    drive(&mut model, p1, 0);
    drive(&mut model, p2, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 4);
    drive(&mut model, p2, 0);
    drive(&mut model, p3, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 6);
    drive(&mut model, p3, 0);
    drive(&mut model, p0, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 8);

    let mut model = Model::new();
    let ap = signal(&mut model, "A+", 1);
    let am = signal(&mut model, "A-", 1);
    let bp = signal(&mut model, "B+", 1);
    let bm = signal(&mut model, "B-", 1);
    let s0 = signal(&mut model, "S0", 1);
    let s1 = signal(&mut model, "S1", 1);
    let (node, handle) = StepperMotorBipolarNode::new(ap, am, bp, bm, s0, s1, false);
    model.add_node(&[ap, am, bp, bm], Box::new(node));
    model.init_noise(false);
    drive(&mut model, ap, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 0);
    drive(&mut model, ap, 0);
    drive(&mut model, bp, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 2);
    drive(&mut model, bp, 0);
    drive(&mut model, am, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 4);
    drive(&mut model, am, 0);
    drive(&mut model, bm, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 6);
    drive(&mut model, bm, 0);
    drive(&mut model, ap, 1);
    model.do_step();
    assert_eq!(handle.lock().unwrap().pos(), 8);
    assert_eq!(model.signals[s0].value, 0);
    assert_eq!(model.signals[s1].value, 0);
}

// ---------------------------------------------------------------------------
// instantiate_peripheral
// ---------------------------------------------------------------------------

fn element(name: &str, attrs: &[(&str, AttrValue)]) -> DigElement {
    let mut a = Attrs::new();
    for (k, v) in attrs {
        a.insert(*k, v.clone());
    }
    DigElement {
        element_name: name.to_string(),
        attributes: a,
        pos: (0, 0),
    }
}

#[test]
fn instantiate_peripheral_handles_all_supported_elements() {
    // Non-peripheral elements are left to the builder.
    let mut model = Model::new();
    assert!(instantiate_peripheral(&element("And", &[]), &[], &[], &mut model).is_none());

    // Terminal.
    let mut model = Model::new();
    let d = signal(&mut model, "D", 8);
    let c = signal(&mut model, "C", 1);
    let en = signal(&mut model, "en", 1);
    let el = element(
        "Terminal",
        &[
            ("termWidth", AttrValue::text("10")),
            ("termHeight", AttrValue::text("5")),
        ],
    );
    assert!(matches!(
        instantiate_peripheral(&el, &[d, c, en], &[], &mut model),
        Some(Ok(()))
    ));

    // Keyboard.
    let mut model = Model::new();
    let c = signal(&mut model, "C", 1);
    let en = signal(&mut model, "en", 1);
    let d = signal(&mut model, "D", 16);
    let av = signal(&mut model, "av", 1);
    assert!(matches!(
        instantiate_peripheral(&element("Keyboard", &[]), &[c, en], &[d, av], &mut model),
        Some(Ok(()))
    ));

    // VGA.
    let mut model = Model::new();
    let r = signal(&mut model, "R", 3);
    let g = signal(&mut model, "G", 3);
    let b = signal(&mut model, "B", 3);
    let h = signal(&mut model, "H", 1);
    let v = signal(&mut model, "V", 1);
    let c = signal(&mut model, "C", 1);
    assert!(matches!(
        instantiate_peripheral(&element("VGA", &[]), &[r, g, b, h, v, c], &[], &mut model),
        Some(Ok(()))
    ));

    // GraphicCard.
    let mut model = Model::new();
    let addr = signal(&mut model, "A", 3);
    let str_in = signal(&mut model, "str", 1);
    let clk = signal(&mut model, "C", 1);
    let ld = signal(&mut model, "ld", 1);
    let bank = signal(&mut model, "B", 1);
    let din = signal(&mut model, "D_in", 8);
    let out = signal(&mut model, "D", 8);
    let el = element(
        "GraphicCard",
        &[
            ("graphicWidth", AttrValue::text("2")),
            ("graphicHeight", AttrValue::text("2")),
            ("Bits", AttrValue::text("8")),
        ],
    );
    assert!(matches!(
        instantiate_peripheral(&el, &[addr, str_in, clk, ld, bank, din], &[out], &mut model),
        Some(Ok(()))
    ));
    model.init_noise(false);
    drive(&mut model, addr, 1);
    drive(&mut model, din, 2);
    drive(&mut model, str_in, 1);
    drive(&mut model, clk, 1);
    model.do_step();
    drive(&mut model, clk, 0);
    drive(&mut model, str_in, 0);
    drive(&mut model, ld, 1);
    model.do_step();
    assert_eq!(model.signals[out].value, 2);

    // LedMatrix.
    let mut model = Model::new();
    let row = signal(&mut model, "r-data", 8);
    let col = signal(&mut model, "c-addr", 3);
    assert!(matches!(
        instantiate_peripheral(&element("LedMatrix", &[]), &[row, col], &[], &mut model),
        Some(Ok(()))
    ));

    // MIDI (without program change).
    let mut model = Model::new();
    let n = signal(&mut model, "N", 7);
    let vol = signal(&mut model, "V", 7);
    let on_off = signal(&mut model, "OnOff", 1);
    let en = signal(&mut model, "en", 1);
    let clk = signal(&mut model, "C", 1);
    assert!(matches!(
        instantiate_peripheral(
            &element("MIDI", &[]),
            &[n, vol, on_off, en, clk],
            &[],
            &mut model
        ),
        Some(Ok(()))
    ));

    // RotEncoder.
    let mut model = Model::new();
    let a = signal(&mut model, "A", 1);
    let b = signal(&mut model, "B", 1);
    assert!(matches!(
        instantiate_peripheral(&element("RotEncoder", &[]), &[], &[a, b], &mut model),
        Some(Ok(()))
    ));

    // StepperMotorUnipolar.
    let mut model = Model::new();
    let p0 = signal(&mut model, "P0", 1);
    let p1 = signal(&mut model, "P1", 1);
    let p2 = signal(&mut model, "P2", 1);
    let p3 = signal(&mut model, "P3", 1);
    let com = signal(&mut model, "com", 1);
    let s0 = signal(&mut model, "S0", 1);
    let s1 = signal(&mut model, "S1", 1);
    assert!(matches!(
        instantiate_peripheral(
            &element("StepperMotorUnipolar", &[]),
            &[p0, p1, p2, p3, com],
            &[s0, s1],
            &mut model
        ),
        Some(Ok(()))
    ));
    model.init_noise(false);
    drive(&mut model, p0, 1);
    model.do_step();
    // Java `Keys.INVERT_OUTPUT` defaults to true, so S0 is low at position 0.
    assert_eq!(model.signals[s0].value, 0);

    // An explicit invertOutput=false restores the non-inverted limit switch.
    let mut model = Model::new();
    let p0 = signal(&mut model, "P0", 1);
    let p1 = signal(&mut model, "P1", 1);
    let p2 = signal(&mut model, "P2", 1);
    let p3 = signal(&mut model, "P3", 1);
    let com = signal(&mut model, "com", 1);
    let s0 = signal(&mut model, "S0", 1);
    let s1 = signal(&mut model, "S1", 1);
    let el = element(
        "StepperMotorUnipolar",
        &[("invertOutput", AttrValue::text("false"))],
    );
    assert!(matches!(
        instantiate_peripheral(&el, &[p0, p1, p2, p3, com], &[s0, s1], &mut model),
        Some(Ok(()))
    ));
    model.init_noise(false);
    assert_eq!(model.signals[s0].value, 1);

    // StepperMotorBipolar.
    let mut model = Model::new();
    let ap = signal(&mut model, "A+", 1);
    let am = signal(&mut model, "A-", 1);
    let bp = signal(&mut model, "B+", 1);
    let bm = signal(&mut model, "B-", 1);
    let s0 = signal(&mut model, "S0", 1);
    let s1 = signal(&mut model, "S1", 1);
    assert!(matches!(
        instantiate_peripheral(
            &element("StepperMotorBipolar", &[]),
            &[ap, am, bp, bm],
            &[s0, s1],
            &mut model
        ),
        Some(Ok(()))
    ));

    // Missing pins are reported as errors instead of panicking.
    let mut model = Model::new();
    let d = signal(&mut model, "D", 8);
    let res = instantiate_peripheral(&element("Terminal", &[]), &[d], &[], &mut model);
    assert!(matches!(res, Some(Err(_))));
}

// ---------------------------------------------------------------------------
// Runtime handles / snapshots for the GUI
// ---------------------------------------------------------------------------

#[test]
fn peripheral_collector_records_handles_and_snapshots() {
    let mut model = Model::new();
    let term_data = signal(&mut model, "term_d", 8);
    let term_clk = signal(&mut model, "term_c", 1);
    let term_en = signal(&mut model, "term_en", 1);
    let kb_clk = signal(&mut model, "kb_c", 1);
    let kb_en = signal(&mut model, "kb_en", 1);
    let kb_data = signal(&mut model, "kb_d", 16);
    let kb_av = signal(&mut model, "kb_av", 1);
    let vga_r = signal(&mut model, "vga_r", 3);
    let vga_g = signal(&mut model, "vga_g", 3);
    let vga_b = signal(&mut model, "vga_b", 3);
    let vga_h = signal(&mut model, "vga_h", 1);
    let vga_v = signal(&mut model, "vga_v", 1);
    let vga_c = signal(&mut model, "vga_c", 1);
    let gc_addr = signal(&mut model, "gc_a", 3);
    let gc_str = signal(&mut model, "gc_str", 1);
    let gc_clk = signal(&mut model, "gc_c", 1);
    let gc_ld = signal(&mut model, "gc_ld", 1);
    let gc_bank = signal(&mut model, "gc_b", 1);
    let gc_din = signal(&mut model, "gc_din", 8);
    let gc_out = signal(&mut model, "gc_d", 8);
    let led_row = signal(&mut model, "led_row", 8);
    let led_col = signal(&mut model, "led_col", 3);
    let midi_n = signal(&mut model, "midi_n", 7);
    let midi_v = signal(&mut model, "midi_v", 7);
    let midi_on = signal(&mut model, "midi_on", 1);
    let midi_en = signal(&mut model, "midi_en", 1);
    let midi_c = signal(&mut model, "midi_c", 1);
    let rot_a = signal(&mut model, "rot_a", 1);
    let rot_b = signal(&mut model, "rot_b", 1);
    let st_p0 = signal(&mut model, "st_p0", 1);
    let st_p1 = signal(&mut model, "st_p1", 1);
    let st_p2 = signal(&mut model, "st_p2", 1);
    let st_p3 = signal(&mut model, "st_p3", 1);
    let st_com = signal(&mut model, "st_com", 1);
    let st_s0 = signal(&mut model, "st_s0", 1);
    let st_s1 = signal(&mut model, "st_s1", 1);
    let bi_ap = signal(&mut model, "bi_ap", 1);
    let bi_am = signal(&mut model, "bi_am", 1);
    let bi_bp = signal(&mut model, "bi_bp", 1);
    let bi_bm = signal(&mut model, "bi_bm", 1);
    let bi_s0 = signal(&mut model, "bi_s0", 1);
    let bi_s1 = signal(&mut model, "bi_s1", 1);

    let (result, instances) = collect_peripherals(|| {
        vec![
            instantiate_peripheral(
                &element("Terminal", &[("Label", AttrValue::text("term1"))]),
                &[term_data, term_clk, term_en],
                &[],
                &mut model,
            ),
            instantiate_peripheral(
                &element("Keyboard", &[("Label", AttrValue::text("kb1"))]),
                &[kb_clk, kb_en],
                &[kb_data, kb_av],
                &mut model,
            ),
            instantiate_peripheral(
                &element("VGA", &[]),
                &[vga_r, vga_g, vga_b, vga_h, vga_v, vga_c],
                &[],
                &mut model,
            ),
            instantiate_peripheral(
                &element(
                    "GraphicCard",
                    &[
                        ("graphicWidth", AttrValue::text("4")),
                        ("graphicHeight", AttrValue::text("3")),
                        ("Bits", AttrValue::text("8")),
                    ],
                ),
                &[gc_addr, gc_str, gc_clk, gc_ld, gc_bank, gc_din],
                &[gc_out],
                &mut model,
            ),
            instantiate_peripheral(
                &element("LedMatrix", &[]),
                &[led_row, led_col],
                &[],
                &mut model,
            ),
            instantiate_peripheral(
                &element("MIDI", &[("midiChannel", AttrValue::text("3"))]),
                &[midi_n, midi_v, midi_on, midi_en, midi_c],
                &[],
                &mut model,
            ),
            instantiate_peripheral(
                &element("RotEncoder", &[("Label", AttrValue::text("rot1"))]),
                &[],
                &[rot_a, rot_b],
                &mut model,
            ),
            instantiate_peripheral(
                &element("StepperMotorUnipolar", &[]),
                &[st_p0, st_p1, st_p2, st_p3, st_com],
                &[st_s0, st_s1],
                &mut model,
            ),
            instantiate_peripheral(
                &element("StepperMotorBipolar", &[]),
                &[bi_ap, bi_am, bi_bp, bi_bm],
                &[bi_s0, bi_s1],
                &mut model,
            ),
        ]
    });
    assert!(result.iter().all(|r| matches!(r, Some(Ok(())))));
    assert_eq!(instances.len(), 9);

    let kinds: Vec<PeripheralKind> = instances.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        vec![
            PeripheralKind::Terminal,
            PeripheralKind::Keyboard,
            PeripheralKind::Vga,
            PeripheralKind::GraphicCard,
            PeripheralKind::LedMatrix,
            PeripheralKind::Midi,
            PeripheralKind::RotEncoder,
            PeripheralKind::StepperMotorUnipolar,
            PeripheralKind::StepperMotorBipolar,
        ]
    );
    assert_eq!(instances[0].label, "term1");
    assert_eq!(instances[0].display_label(), "term1");
    assert_eq!(instances[2].display_label(), "VGA");
    for kind in PeripheralKind::ALL {
        assert_eq!(
            PeripheralKind::from_element_name(kind.element_name()),
            Some(kind)
        );
    }

    // Terminal: input appends to the display buffer.
    let term = &instances[0];
    assert!(matches!(term.snapshot(), PeripheralState::Terminal(_)));
    assert!(term.apply_input(&PeripheralInput::Terminal {
        label: "term1".into(),
        text: "hi".into(),
    }));
    match term.snapshot() {
        PeripheralState::Terminal(s) => {
            assert_eq!(s.text, "hi");
            assert!(s.screen);
            assert_eq!(s.width, 50);
            assert_eq!(s.height, 25);
            assert_eq!(s.cursor_col, 2);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // Keyboard: key presses enter the queue.
    let kb = &instances[1];
    assert!(kb.apply_input(&PeripheralInput::Keyboard {
        label: "kb1".into(),
        code: 65,
    }));
    assert!(kb.apply_input(&PeripheralInput::KeyboardText {
        label: "kb1".into(),
        text: "BC".into(),
    }));
    match kb.snapshot() {
        PeripheralState::Keyboard(s) => {
            assert_eq!(s.queue, vec![65, 66, 67]);
            assert_eq!(s.text, "ABC");
            assert!(s.available);
            assert_eq!(s.data, None);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // VGA: no mode yet, empty frame buffer.
    match instances[2].snapshot() {
        PeripheralState::Vga(s) => {
            assert!(s.mode.is_none());
            assert_eq!((s.width, s.height), (0, 0));
            assert!(s.rgba.is_empty());
            assert_eq!(s.r_bits, 3);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // GraphicCard: 4x3 RGBA frame buffer.
    match instances[3].snapshot() {
        PeripheralState::GraphicCard(s) => {
            assert_eq!((s.width, s.height), (4, 3));
            assert_eq!(s.bits, 8);
            assert_eq!(s.rgba.len(), 4 * 3 * 4);
            assert_eq!(s.memory_len, 24);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // LedMatrix: 8x8 default matrix.
    match instances[4].snapshot() {
        PeripheralState::LedMatrix(s) => {
            assert_eq!((s.width, s.height), (8, 8));
            assert_eq!(s.lit.len(), 64);
            assert_eq!(s.data.len(), 8);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // MIDI: configuration and empty event log. `available` depends on the
    // host MIDI output device (winmm), so it is not asserted here.
    match instances[5].snapshot() {
        PeripheralState::Midi(s) => {
            assert_eq!(s.channel, 3);
            assert!(s.events.is_empty());
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // RotEncoder: rotation and button inputs update the snapshot.
    let rot = &instances[6];
    assert!(rot.apply_input(&PeripheralInput::RotEncoder {
        label: "rot1".into(),
        delta: 1,
    }));
    assert!(rot.apply_input(&PeripheralInput::RotEncoderButton {
        label: "rot1".into(),
        pressed: true,
    }));
    match rot.snapshot() {
        PeripheralState::RotEncoder(s) => {
            assert_eq!(s.state, 1);
            assert_eq!(s.outputs, (false, true));
            assert!(s.button);
            assert!((s.angle_degrees - 11.25).abs() < 1e-9);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // Stepper motors.
    match instances[7].snapshot() {
        PeripheralState::StepperMotorUnipolar(s) => {
            assert_eq!(s.kind, StepperKind::Unipolar);
            assert_eq!(s.pos, 0);
            assert!(s.invert_out);
            assert_eq!(s.coil_states, [false; 4]);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }
    match instances[8].snapshot() {
        PeripheralState::StepperMotorBipolar(s) => {
            assert_eq!(s.kind, StepperKind::Bipolar);
            assert_eq!(s.pos, 0);
            assert_eq!(s.coil_state, CoilState::default());
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // Mismatched inputs are rejected.
    assert!(!instances[0].apply_input(&PeripheralInput::Keyboard {
        label: "term1".into(),
        code: 65,
    }));
}

#[test]
fn rot_encoder_handle_drives_model_without_input_pins() {
    let mut model = Model::new();
    let a = signal(&mut model, "A", 1);
    let b = signal(&mut model, "B", 1);
    let button = signal(&mut model, "btn", 1);
    let (node, handle) = RotEncoderNode::new(a, b, Some(button));
    model.add_node(&[], Box::new(node));
    model.init_noise(false);
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 0));
    assert_eq!(handle.output_signals(), Some((a, b)));

    // The node has no input pins, so rotating alone does not schedule it.
    handle.rotate(1);
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 0));

    // `drive_model` mirrors Java's shape setting the output values directly.
    assert!(handle.drive_model(&mut model).unwrap());
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (0, 1));

    handle.rotate(1);
    handle.press();
    assert!(handle.drive_model(&mut model).unwrap());
    model.do_step();
    assert_eq!((model.signals[a].value, model.signals[b].value), (1, 1));
    assert_eq!(model.signals[button].value, 1);

    // A detached handle cannot drive a model.
    let detached = RotEncoderHandle::new();
    assert!(!detached.drive_model(&mut model).unwrap());
    assert_eq!(detached.output_signals(), None);
}

#[test]
fn telnet_handle_logs_traffic_and_sends_bytes() {
    let server = TelnetServer::bind(0).unwrap();
    let handle = PeripheralHandle::Telnet(server.clone());
    match handle.snapshot() {
        PeripheralState::Telnet(s) => {
            assert_eq!(s.port, server.port());
            assert!(s.alive);
            assert!(!s.connected);
            assert!(s.log.is_empty());
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }

    // Sending without a client is a no-op for the socket but still logged.
    assert!(handle.apply_input(&PeripheralInput::Telnet {
        label: "telnet".into(),
        bytes: b"hi".to_vec(),
    }));
    let log = server.log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].direction, TelnetDirection::Sent);
    assert_eq!(log[0].bytes, b"hi");

    let mut client = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    assert!(wait_until(|| server.is_connected(), Duration::from_secs(2)));
    client.write_all(b"ab").unwrap();
    client.flush().unwrap();
    assert!(wait_until(
        || server.buffered_len() == 2,
        Duration::from_secs(2)
    ));
    server.send_bytes(b"ok");
    let mut buf = [0u8; 2];
    client.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"ok");

    let log = server.log();
    assert!(log.iter().any(|e| {
        e.direction == TelnetDirection::Sent && (e.bytes == b"hi" || e.bytes == b"ok")
    }));
    assert!(
        log.iter()
            .any(|e| e.direction == TelnetDirection::Received && e.bytes == b"ab")
    );
    match handle.snapshot() {
        PeripheralState::Telnet(s) => {
            assert!(s.connected);
            assert_eq!(s.buffered_len, 2);
            assert!(!s.log.is_empty());
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }
    server.clear_log();
    assert!(server.log().is_empty());
    server.shutdown();
}

#[test]
fn midi_handle_records_events_and_clears() {
    let mut model = Model::new();
    let note = signal(&mut model, "N", 7);
    let volume = signal(&mut model, "V", 7);
    let on_off = signal(&mut model, "OnOff", 1);
    let en = signal(&mut model, "en", 1);
    let clock = signal(&mut model, "C", 1);
    let config = MidiConfig::new(2, "piano", false).unwrap();
    let (node, handle) =
        MidiNode::null_with_handle(config, note, volume, on_off, None, en, clock).unwrap();
    model.add_node(&[clock], Box::new(node));
    model.init_noise(false);
    drive(&mut model, note, 60);
    drive(&mut model, volume, 100);
    drive(&mut model, on_off, 1);
    drive(&mut model, en, 1);
    drive(&mut model, clock, 1);
    model.do_step();
    drive(&mut model, clock, 0);
    model.do_step();
    drive(&mut model, on_off, 0);
    drive(&mut model, clock, 1);
    model.do_step();

    let events = handle.events();
    assert_eq!(
        events,
        vec![
            MidiEvent::NoteOn {
                channel: 2,
                note: 60,
                velocity: 100
            },
            MidiEvent::NoteOff {
                channel: 2,
                note: 60
            },
        ]
    );
    match PeripheralHandle::Midi(handle.clone()).snapshot() {
        PeripheralState::Midi(s) => {
            assert_eq!(s.channel, 2);
            assert_eq!(s.instrument, "piano");
            assert!(!s.available);
            assert_eq!(s.events.len(), 2);
        }
        other => panic!("unexpected snapshot: {other:?}"),
    }
    handle.clear();
    assert!(handle.events().is_empty());
}

#[test]
fn keyboard_matrix_covers_control_keys() {
    let rows = keyboard_matrix();
    assert!(!rows.is_empty());
    let codes: Vec<u16> = rows
        .iter()
        .flat_map(|row| row.iter().map(|key| key.code))
        .collect();
    for expected in [8u16, 9, 13, 17, 18, 19, 20, 27, 32, b'A' as u16] {
        assert!(codes.contains(&expected), "missing key code {expected}");
    }
    assert!(rows.iter().all(|row| !row.is_empty()));
    assert!(
        rows.iter()
            .flat_map(|row| row.iter())
            .all(|key| !key.label.is_empty())
    );
}
