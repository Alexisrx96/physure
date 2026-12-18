use physure_script::{parse_phs, PhsInterpreter};

fn main() {
    let program = parse_phs("1 + 1").expect("valid delegation control");
    PhsInterpreter::default()
        .run_statements(&program)
        .expect("control must evaluate");
    println!("delegation completed");
}
