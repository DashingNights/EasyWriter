use ew_doc::freeform::NodeKind;
use ew_doc::shape::{FillRule, Network};

/// 64-bit FNV-1a's offset basis.
const OFFSET: u64 = 0xcbf29ce484222325;
/// 64-bit FNV-1a's prime.
const PRIME: u64 = 0x100000001b3;

/// A 64-bit FNV-1a hash of everything numbering and coordinates depend on: `size` (in place of `net.size`), every
/// vertex's place, kind and own corner, every segment's ends, tangents and `bare`, the fill rule and every region's
/// loops. Region fills and region rules are left out, so two networks equal in every other part hash alike.
pub fn fingerprint(net: &Network, size: [f32; 2]) -> u64 {
    let mut h = Fnv(OFFSET);
    h.f32(size[0]);
    h.f32(size[1]);
    h.count(net.vertices.len());
    for v in &net.vertices {
        h.f32(v.at[0]);
        h.f32(v.at[1]);
        h.byte(match v.kind {
            NodeKind::Corner => 0,
            NodeKind::Smooth => 1,
            NodeKind::Straight => 2,
            NodeKind::Auto => 3,
        });
        match v.corner {
            None => h.byte(0),
            Some(c) => {
                h.byte(1);
                h.f32(c);
            }
        }
    }
    h.count(net.segments.len());
    for s in &net.segments {
        h.u32(s.a);
        h.u32(s.b);
        for c in s.ta.iter().chain(&s.tb) {
            h.f32(*c);
        }
        h.byte(u8::from(s.bare));
    }
    h.byte(match net.rule {
        FillRule::NonZero => 0,
        FillRule::EvenOdd => 1,
    });
    h.count(net.regions.len());
    for r in &net.regions {
        h.count(r.loops.len());
        for l in &r.loops {
            h.count(l.len());
            for v in l {
                h.u32(*v);
            }
        }
    }
    h.0
}

struct Fnv(u64);

impl Fnv {
    fn byte(&mut self, b: u8) {
        self.0 = (self.0 ^ u64::from(b)).wrapping_mul(PRIME);
    }

    fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }

    fn count(&mut self, n: usize) {
        self.u32(n as u32);
    }

    fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
}
