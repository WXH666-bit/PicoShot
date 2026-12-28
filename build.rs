use std::{env, fs, path::PathBuf};

// A rounded blue tile with four viewfinder corners and a mint shutter.
fn icon(n: i32) -> Vec<u8> {
    let mut data = vec![0, 0, 1, 0, 1, 0, n as u8, n as u8, 0, 0, 1, 0, 32, 0];
    let len = 40 + n * n * 4 + n * ((n + 31) / 32) * 4;
    for v in [len, 22, 40, n, n * 2, 0x200001, 0, n * n * 4, 0, 0, 0, 0] {
        data.extend(v.to_le_bytes());
    }
    for y in (0..n).rev() {
        for x in 0..n {
            let mut sum = [0u32; 4];
            for i in 0..16 {
                let sample =
                    |v, sub| ((v as f32 + (sub as f32 + 0.5) / 4.) * 32. / n as f32 - 16.).abs();
                let u = sample(x, i % 4);
                let v = sample(y, i / 4);
                if (u - 8.).max(0.).powi(2) + (v - 8.).max(0.).powi(2) > 64. {
                    continue;
                }
                let rgb = if u * u + v * v < 17. {
                    [95, 255, 207]
                } else if u.max(v) < 11. && u.max(v) > 8.3 && u.min(v) > 3. {
                    [255, 255, 255]
                } else {
                    [29, 92 + ((n - y) * 40 / n) as u32, 232]
                };
                for j in 0..3 {
                    sum[j] += rgb[2 - j];
                }
                sum[3] += 1;
            }
            for c in &sum[..3] {
                data.push((c / sum[3].max(1)) as u8);
            }
            data.push((sum[3] * 255 / 16) as u8);
        }
    }
    data.resize(len as usize + 22, 0);
    data
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let p = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pico.ico");
    fs::write(&p, icon(64)).unwrap();
    winresource::WindowsResource::new()
        .set("ProductName", "PicoShot")
        .set("FileDescription", "PicoShot")
        .set_icon(p.to_str().unwrap())
        .set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
        <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
        <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness></windowsSettings></application>
        </assembly>"#).compile().unwrap();
}
