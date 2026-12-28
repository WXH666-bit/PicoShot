#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct Pt(pub i32, pub i32);

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct Area(pub i32, pub i32, pub i32, pub i32);
pub const L: u8 = 1;
pub const R: u8 = 2;
pub const T: u8 = 4;
pub const B: u8 = 8;

impl Area {
    pub fn from(a: Pt, b: Pt) -> Self {
        Self(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
    }
    pub fn w(self) -> i32 {
        self.2 - self.0
    }
    pub fn h(self) -> i32 {
        self.3 - self.1
    }
    pub fn has(self, Pt(x, y): Pt) -> bool {
        x >= self.0 && y >= self.1 && x < self.2 && y < self.3
    }
    pub fn clip(self, b: Self) -> Option<Self> {
        let a = Self(
            self.0.max(b.0),
            self.1.max(b.1),
            self.2.min(b.2),
            self.3.min(b.3),
        );
        (a.w() > 0 && a.h() > 0).then_some(a)
    }
    pub fn bound(self, p: Pt) -> Pt {
        Pt(p.0.clamp(self.0, self.2), p.1.clamp(self.1, self.3))
    }
    pub fn shift(self, x: i32, y: i32) -> Self {
        Self(self.0 + x, self.1 + y, self.2 + x, self.3 + y)
    }
    pub fn moved(self, start: Pt, p: Pt, screen: Self) -> Self {
        self.shift(
            (p.0 - start.0).clamp(screen.0 - self.0, screen.2 - self.2),
            (p.1 - start.1).clamp(screen.1 - self.1, screen.3 - self.3),
        )
    }
    pub fn edges(self, Pt(x, y): Pt, d: i32) -> u8 {
        if x < self.0 - d || x > self.2 + d || y < self.1 - d || y > self.3 + d {
            return 0;
        }
        let hor = if (x - self.0).abs() <= d {
            L
        } else if (x - self.2).abs() <= d {
            R
        } else {
            0
        };
        let ver = if (y - self.1).abs() <= d {
            T
        } else if (y - self.3).abs() <= d {
            B
        } else {
            0
        };
        hor | ver
    }
    pub fn resized(self, e: u8, p: Pt) -> Self {
        let mut a = self;
        if e & L != 0 {
            a.0 = p.0.min(self.2 - 1)
        }
        if e & R != 0 {
            a.2 = p.0.max(self.0 + 1)
        }
        if e & T != 0 {
            a.1 = p.1.min(self.3 - 1)
        }
        if e & B != 0 {
            a.3 = p.1.max(self.1 + 1)
        }
        a
    }
    pub fn toolbar(self, screen: Self, w: i32, h: i32, gap: i32) -> Self {
        let x = (self.2 - w).clamp(screen.0, (screen.2 - w).max(screen.0));
        let y = if self.3 + gap + h <= screen.3 {
            self.3 + gap
        } else if self.1 - gap - h >= screen.1 {
            self.1 - gap - h
        } else {
            (self.3 - h - gap).clamp(screen.1, (screen.3 - h).max(screen.1))
        };
        Self(x, y, x + w, y + h)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub mods: u32,
    pub vk: u32,
}
impl Default for Key {
    fn default() -> Self {
        Self { mods: 3, vk: 65 }
    }
}
impl Key {
    pub const OFF: Self = Self { mods: 0, vk: 0 };
    pub fn code(self) -> u32 {
        self.mods << 16 | self.vk
    }
    pub fn decode(code: u32) -> Option<Self> {
        let k = Self {
            mods: code >> 16,
            vk: code & 65535,
        };
        (k == Self::OFF
            || (((1..16).contains(&k.mods) || (k.mods == 0 && (112..=122).contains(&k.vk)))
                && (1..255).contains(&k.vk)
                && !matches!(k.vk,16..=18|91|92|123|160..=165)))
        .then_some(k)
    }
}
