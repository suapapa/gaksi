use std::path::PathBuf;

fn main() {
    let proto_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proto");
    let proto_file = proto_root.join("ravartar/v1/ravartar.proto");
    println!("cargo:rerun-if-changed={}", proto_file.display());

    let descriptors =
        protox::compile([&proto_file], [&proto_root]).expect("compile ravartar proto");
    tonic_prost_build::configure()
        .build_client(true)
        .build_server(true)
        .compile_fds(descriptors)
        .expect("generate ravartar gRPC bindings");
}
