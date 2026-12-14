//! O manifesto do `.exe` precisa ser um XML bem formado: o Windows recusa o `.exe` inteiro
//! (`side-by-side configuration is incorrect`) quando o manifesto embutido não é válido, e um
//! comentário com `--` já basta para quebrar. Roda em qualquer sistema, sem o Windows.

use std::path::Path;

#[test]
fn manifesto_do_exe_e_xml_bem_formado() {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("driverprecision.exe.manifest");
    let texto = std::fs::read_to_string(&caminho).expect("ler driverprecision.exe.manifest");
    roxmltree::Document::parse(&texto).expect("driverprecision.exe.manifest é XML válido");

    // O `assembly` é o elemento raiz e o `requireAdministrator` é o que dá a elevação do Python.
    let documento = roxmltree::Document::parse(&texto).unwrap();
    let raiz = documento.root_element();
    assert_eq!(raiz.tag_name().name(), "assembly");
    assert!(
        texto.contains("level=\"requireAdministrator\""),
        "o manifesto precisa pedir elevação (requireAdministrator)"
    );
}
