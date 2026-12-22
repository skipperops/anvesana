// Compile/run smoke for one uutils coreutils crate (plan S8).
// uu_cat is not linked into the shipped engine; its process-global stdio and
// platform cfg gaps are evidence for the topology decision.
fn main() {
    std::process::exit(uu_cat::uumain(std::env::args_os()));
}
