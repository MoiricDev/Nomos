//! Fresh Sans-I/O Bench-48 chunk 01 (Transport Framing & Wire Codecs: tasks 00..03).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_01: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-00",
        split: SansIoSplit::Holdout,
        mechanism: "leb128_varint_decoder",
        struct_name: "VarintDecoder",
        fn_name: "push_byte",
        user_prompt: "Pure-Rust Sans-I/O task (LEB128 7-bit unsigned varint decoder):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VarintOut { NeedMore, Value(u64), Overflow }
pub struct VarintDecoder { pub acc: u64, pub shift: u32 }
```
Implement `pub fn push_byte(&mut self, byte: u8) -> VarintOut`:
- If `shift >= 63 && byte > 1` (or `shift > 63`), reset `acc = 0; shift = 0;` and return `Overflow`.
- Add `u64::from(byte & 0x7f) << shift` into `acc`.
- If `(byte & 0x80) == 0`, take `out = acc`, reset `acc = 0; shift = 0;`, return `Value(out)`.
- Else `shift += 7;` and return `NeedMore`.
Output ONLY `pub fn push_byte(&mut self, byte: u8) -> VarintOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum VarintOut { NeedMore, Value(u64), Overflow }
#[allow(dead_code)] pub struct VarintDecoder { pub acc: u64, pub shift: u32 }",
        gold_fn: "pub fn push_byte(&mut self, byte: u8) -> VarintOut {
    if self.shift > 63 || (self.shift == 63 && byte > 1) {
        self.acc = 0;
        self.shift = 0;
        return VarintOut::Overflow;
    }
    self.acc |= u64::from(byte & 0x7f) << self.shift;
    if (byte & 0x80) == 0 {
        let val = self.acc;
        self.acc = 0;
        self.shift = 0;
        VarintOut::Value(val)
    } else {
        self.shift += 7;
        VarintOut::NeedMore
    }
}",
        held_out_tests: "#[test] fn test_varint_decoder() {
    let mut d = VarintDecoder { acc: 0, shift: 0 };
    assert_eq!(d.push_byte(0x05), VarintOut::Value(5));
    assert_eq!(d.push_byte(0xac), VarintOut::NeedMore);
    assert_eq!(d.push_byte(0x02), VarintOut::Value(300));
    for _ in 0..9 { assert_eq!(d.push_byte(0xff), VarintOut::NeedMore); }
    assert_eq!(d.push_byte(0x02), VarintOut::Overflow);
    assert_eq!(d.push_byte(0x7f), VarintOut::Value(127));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-01",
        split: SansIoSplit::Holdout,
        mechanism: "crlf_line_scanner",
        struct_name: "LineSplitter",
        fn_name: "scan",
        user_prompt: "Pure-Rust Sans-I/O task (bounded CRLF line scanner):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineScan { Incomplete, LineEnd(usize), TooLong }
pub struct LineSplitter { pub max_len: usize, pub cursor: usize, pub saw_cr: bool }
```
Implement `pub fn scan(&mut self, buf: &[u8]) -> LineScan`:
- Scan from `cursor` while `cursor < buf.len()`:
  - If `cursor >= max_len`, return `TooLong`.
  - Read `b = buf[cursor]; cursor += 1`.
  - If `saw_cr && b == b'\\n'`, reset `let end = cursor; cursor = 0; saw_cr = false; return LineEnd(end);`
  - Set `saw_cr = b == b'\\r'`.
- Return `Incomplete`.
Output ONLY `pub fn scan(&mut self, buf: &[u8]) -> LineScan { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LineScan { Incomplete, LineEnd(usize), TooLong }
#[allow(dead_code)] pub struct LineSplitter { pub max_len: usize, pub cursor: usize, pub saw_cr: bool }",
        gold_fn: "pub fn scan(&mut self, buf: &[u8]) -> LineScan {
    while self.cursor < buf.len() {
        if self.cursor >= self.max_len {
            return LineScan::TooLong;
        }
        let b = buf[self.cursor];
        self.cursor += 1;
        if self.saw_cr && b == b'\\n' {
            let end = self.cursor;
            self.cursor = 0;
            self.saw_cr = false;
            return LineScan::LineEnd(end);
        }
        self.saw_cr = b == b'\\r';
    }
    LineScan::Incomplete
}",
        held_out_tests: "#[test] fn test_line_splitter() {
    let mut s = LineSplitter { max_len: 16, cursor: 0, saw_cr: false };
    assert_eq!(s.scan(b\"hel\"), LineScan::Incomplete);
    assert_eq!(s.scan(b\"hello\\r\"), LineScan::Incomplete);
    assert_eq!(s.scan(b\"hello\\r\\nworld\"), LineScan::LineEnd(7));
    assert_eq!(s.cursor, 0);
    let mut s2 = LineSplitter { max_len: 4, cursor: 0, saw_cr: false };
    assert_eq!(s2.scan(b\"abcde\"), LineScan::TooLong);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-02",
        split: SansIoSplit::Holdout,
        mechanism: "chunked_transfer_fsm",
        struct_name: "ChunkedBodyFsm",
        fn_name: "advance",
        user_prompt: "Pure-Rust Sans-I/O task (HTTP chunked body FSM):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChunkPhase { ExpectSize, ReadingData(usize), ExpectCrlf, Done, Failed }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChunkEvt { HeaderSize(usize), BodyBytes(usize), GotCrlf }
pub struct ChunkedBodyFsm { pub phase: ChunkPhase, pub total_bytes: usize }
```
Implement `pub fn advance(&mut self, ev: ChunkEvt) -> ChunkPhase`:
- If `phase` is `Done` or `Failed`, return `phase`.
- `(ExpectSize, HeaderSize(0))` -> `phase = Done`. `(ExpectSize, HeaderSize(n))` -> `phase = ReadingData(n)`.
- `(ReadingData(rem), BodyBytes(k))` where `k > 0 && k <= rem`: `total_bytes += k`; if `k == rem` `phase = ExpectCrlf` else `phase = ReadingData(rem - k)`.
- `(ExpectCrlf, GotCrlf)` -> `phase = ExpectSize`.
- Any other pair -> `phase = Failed`. Return `self.phase`.
Output ONLY `pub fn advance(&mut self, ev: ChunkEvt) -> ChunkPhase { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ChunkPhase { ExpectSize, ReadingData(usize), ExpectCrlf, Done, Failed }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ChunkEvt { HeaderSize(usize), BodyBytes(usize), GotCrlf }
#[allow(dead_code)] pub struct ChunkedBodyFsm { pub phase: ChunkPhase, pub total_bytes: usize }",
        gold_fn: "pub fn advance(&mut self, ev: ChunkEvt) -> ChunkPhase {
    if matches!(self.phase, ChunkPhase::Done | ChunkPhase::Failed) {
        return self.phase;
    }
    self.phase = match (self.phase, ev) {
        (ChunkPhase::ExpectSize, ChunkEvt::HeaderSize(0)) => ChunkPhase::Done,
        (ChunkPhase::ExpectSize, ChunkEvt::HeaderSize(n)) => ChunkPhase::ReadingData(n),
        (ChunkPhase::ReadingData(rem), ChunkEvt::BodyBytes(k)) if k > 0 && k <= rem => {
            self.total_bytes += k;
            if k == rem { ChunkPhase::ExpectCrlf } else { ChunkPhase::ReadingData(rem - k) }
        }
        (ChunkPhase::ExpectCrlf, ChunkEvt::GotCrlf) => ChunkPhase::ExpectSize,
        _ => ChunkPhase::Failed,
    };
    self.phase
}",
        held_out_tests: "#[test] fn test_chunked_body_fsm() {
    let mut f = ChunkedBodyFsm { phase: ChunkPhase::ExpectSize, total_bytes: 0 };
    assert_eq!(f.advance(ChunkEvt::HeaderSize(5)), ChunkPhase::ReadingData(5));
    assert_eq!(f.advance(ChunkEvt::BodyBytes(3)), ChunkPhase::ReadingData(2));
    assert_eq!(f.advance(ChunkEvt::BodyBytes(2)), ChunkPhase::ExpectCrlf);
    assert_eq!(f.advance(ChunkEvt::GotCrlf), ChunkPhase::ExpectSize);
    assert_eq!(f.advance(ChunkEvt::HeaderSize(0)), ChunkPhase::Done);
    assert_eq!(f.total_bytes, 5);
    assert_eq!(f.advance(ChunkEvt::GotCrlf), ChunkPhase::Done);
    let mut f2 = ChunkedBodyFsm { phase: ChunkPhase::ExpectSize, total_bytes: 0 };
    assert_eq!(f2.advance(ChunkEvt::GotCrlf), ChunkPhase::Failed);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-03",
        split: SansIoSplit::Holdout,
        mechanism: "cobs_zero_framing",
        struct_name: "CobsStreamDecoder",
        fn_name: "feed",
        user_prompt: "Pure-Rust Sans-I/O task (COBS zero-delimited byte decoder state):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CobsAction { NeedByte, EmitByte(u8), FrameComplete, FramingError }
pub struct CobsStreamDecoder { pub code: u8, pub block_rem: u8, pub in_frame: bool }
```
Implement `pub fn feed(&mut self, byte: u8) -> CobsAction`:
- If `byte == 0`: if `in_frame && block_rem == 0`, reset `code = 0; block_rem = 0; in_frame = false;` return `FrameComplete`; else reset `code = 0; block_rem = 0; in_frame = false;` return `FramingError`.
- If `!in_frame || block_rem == 0`: let `emit_zero = in_frame && code < 0xff`; set `code = byte; block_rem = byte - 1; in_frame = true;`; if `emit_zero` return `EmitByte(0)` else `NeedByte`.
- Else (`block_rem > 0`): `block_rem -= 1; return EmitByte(byte);`.
Output ONLY `pub fn feed(&mut self, byte: u8) -> CobsAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CobsAction { NeedByte, EmitByte(u8), FrameComplete, FramingError }
#[allow(dead_code)] pub struct CobsStreamDecoder { pub code: u8, pub block_rem: u8, pub in_frame: bool }",
        gold_fn: "pub fn feed(&mut self, byte: u8) -> CobsAction {
    if byte == 0 {
        let ok = self.in_frame && self.block_rem == 0;
        self.code = 0;
        self.block_rem = 0;
        self.in_frame = false;
        return if ok { CobsAction::FrameComplete } else { CobsAction::FramingError };
    }
    if !self.in_frame || self.block_rem == 0 {
        let emit_zero = self.in_frame && self.code < 0xff;
        self.code = byte;
        self.block_rem = byte - 1;
        self.in_frame = true;
        if emit_zero { CobsAction::EmitByte(0) } else { CobsAction::NeedByte }
    } else {
        self.block_rem -= 1;
        CobsAction::EmitByte(byte)
    }
}",
        held_out_tests: "#[test] fn test_cobs_decoder() {
    let mut d = CobsStreamDecoder { code: 0, block_rem: 0, in_frame: false };
    assert_eq!(d.feed(0x02), CobsAction::NeedByte);
    assert_eq!(d.feed(0x11), CobsAction::EmitByte(0x11));
    assert_eq!(d.feed(0x02), CobsAction::EmitByte(0));
    assert_eq!(d.feed(0x22), CobsAction::EmitByte(0x22));
    assert_eq!(d.feed(0x00), CobsAction::FrameComplete);
    assert_eq!(d.feed(0x03), CobsAction::NeedByte);
    assert_eq!(d.feed(0x00), CobsAction::FramingError);
}",
    },
];
