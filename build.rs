// Intègre l'icône assets/papier.ico dans papier.exe (visible dans l'Explorateur,
// la barre des tâches et les raccourcis).
fn main() {
    println!("cargo:rerun-if-changed=assets/papier.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/papier.ico");
        res.set("FileDescription", "Papier — classement de documents");
        res.set("ProductName", "Papier");
        if let Err(error) = res.compile() {
            println!("cargo:warning=Icône non intégrée : {error}");
        }
    }
}
