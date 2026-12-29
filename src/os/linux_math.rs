// A program that is built on a new Linux asks its C library for the newest form of these few functions, and an older Linux
// (Ubuntu 22.04 and 24.04, Debian 12) then refuses to start it. Here they are bound to the form that has always been there;
// the results are the same. installer/make_linux.py holds that nothing else of the kind comes in.
#[cfg(target_arch = "x86_64")]
macro_rules! as_ever {
    ($($name:literal)*) => { $(core::arch::global_asm!(
        ".text",
        concat!(".globl ", $name),
        // (not seen from outside: the C library's own calls stay with its own)
        concat!(".hidden ", $name),
        concat!(".type ", $name, ", @function"),
        concat!($name, ":"),
        concat!("jmp *vabrik_first_", $name, "@GOTPCREL(%rip)"),
        concat!(".size ", $name, ", . - ", $name),
        concat!(".symver vabrik_first_", $name, ", ", $name, "@GLIBC_2.2.5"),
        options(att_syntax)
    );)* };
}
#[cfg(target_arch = "x86_64")]
as_ever!("acosf" "acoshf" "asinf" "atan2f" "atanhf" "coshf" "sinhf" "log10f" "tgammaf" "hypot" "hypotf" "fmod" "fmodf");

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_forms_reckon_as_the_new_ones_do() {
        let near = |a: f32, b: f64| assert!((a as f64 - b).abs() <= b.abs() * 3e-7, "{a} {b}");
        for x in [0.1f32, 0.25, 0.5, 0.77] {
            let x = std::hint::black_box(x);
            near(x.acos(), (x as f64).acos());
            near(x.asin(), (x as f64).asin());
            near(x.sinh(), (x as f64).sinh());
            near(x.cosh(), (x as f64).cosh());
            near(x.log10(), (x as f64).log10());
            near(x.atan2(0.3), (x as f64).atan2(0.3f32 as f64));
            near(x.hypot(2.0), (x as f64).hypot(2.0));
            assert!((std::hint::black_box(3.0f64).hypot(4.0) - 5.0).abs() < 1e-12);
        }
    }
}
