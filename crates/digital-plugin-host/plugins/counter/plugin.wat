(module
  ;; Official example plugin: 8-bit synchronous counter with enable and reset.
  ;; State lives in WASM globals; a rising edge on clk increments q when en=1
  ;; (or clears q when rst=1).  No HDL template is provided.
  (memory (export "memory") 4)
  (global $heap (mut i32) (i32.const 32768))
  (global $count (mut i32) (i32.const 0))
  (global $last_clk (mut i32) (i32.const 0))
  (data (i32.const 1024) "{\"name\":\"Counter\",\"description\":\"8-bit synchronous counter with enable and reset (official example plugin)\",\"inputs\":[{\"name\":\"clk\",\"bits\":1},{\"name\":\"en\",\"bits\":1},{\"name\":\"rst\",\"bits\":1}],\"outputs\":[{\"name\":\"q\",\"bits\":8}]}")
  (func (export "digital_abi_version") (result i32) (i32.const 1))
  (func (export "digital_alloc") (param $size i32) (result i32)
    (local $ptr i32)
    (local.set $ptr (global.get $heap))
    (global.set $heap (i32.add (local.get $ptr) (local.get $size)))
    (local.get $ptr))
  (func (export "digital_pins") (param $ptr i32) (param $cap i32) (result i32)
    (if (i32.lt_s (local.get $cap) (i32.const 224))
      (then (return (i32.sub (i32.const 0) (i32.const 224)))))
    (memory.copy (local.get $ptr) (i32.const 1024) (i32.const 224))
    (i32.const 224))
  (func (export "digital_eval") (param $in i32) (param $in_len i32) (param $out i32) (param $out_len i32) (result i32)
    (local $clk i32) (local $en i32) (local $rst i32)
    (local.set $clk (i32.wrap_i64 (i64.load (local.get $in))))
    (local.set $en (i32.wrap_i64 (i64.load (i32.add (local.get $in) (i32.const 8)))))
    (local.set $rst (i32.wrap_i64 (i64.load (i32.add (local.get $in) (i32.const 16)))))
    (if (i32.and (i32.ne (local.get $clk) (i32.const 0))
                 (i32.eq (global.get $last_clk) (i32.const 0)))
      (then
        (if (i32.ne (local.get $rst) (i32.const 0))
          (then (global.set $count (i32.const 0)))
          (else
            (if (i32.ne (local.get $en) (i32.const 0))
              (then (global.set $count
                (i32.and (i32.add (global.get $count) (i32.const 1)) (i32.const 255)))))))))
    (global.set $last_clk (local.get $clk))
    (i64.store (local.get $out) (i64.extend_i32_u (global.get $count)))
    (i32.const 0))
)
