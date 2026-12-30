fn main() {
    println!("cargo:rerun-if-changed=wire.capnp");
    capnpc::CompilerCommand::new()
        .file("wire.capnp")
        .run()
        .expect("compiling wire.capnp requires the Cap'n Proto compiler (capnp) on PATH");
}
