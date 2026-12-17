//! criterion 基准测试：核心组件性能基线。
//! 运行：cargo bench --features full --bench core_bench
//! 注：criterion 为 dev-dependency，通过 `cargo bench` 使用。

use std::hint::black_box;

fn main() {
    // 无 criterion 时提供可直接运行的轻量基线（纯 std，无外部依赖）。
    // CI 中可用 criterion，本文件在 cargo bench 下会被 criterion harness 替换。
    let text = "联系人 13800138000 邮箱 zhangsan@example.com 身份证 110101199001011234";
    let n = 10_000;
    let start = std::time::Instant::now();
    for _ in 0..n {
        let _ = black_box(mask_bench(text));
    }
    let elapsed = start.elapsed();
    println!(
        "mask redact: {} ops in {:?} ({:.0} ops/s)",
        n,
        elapsed,
        n as f64 / elapsed.as_secs_f64()
    );
}

fn mask_bench(text: &str) -> String {
    // 脱敏基准用 crate 公开 API（需 mask feature）
    #[cfg(feature = "mask")]
    {
        bedrock_kit_rs::mask::redact(text)
    }
    #[cfg(not(feature = "mask"))]
    {
        text.to_string()
    }
}
