use std::process;

use rtcc::codegen::CodeGen;
use rtcc::diagnostics::render_diagnostics;
use rtcc::lexer::Lexer;
use rtcc::parser::Parser;
use rtcc::registry::Registry;
use rtcc::typeck::TypeChecker;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        eprintln!("Usage: rtcc <input.rtcc> [output.rc]");
        eprintln!("       rtcc --check <input.rtcc>    # type-check only");
        process::exit(1);
    }

    let check_only = args.iter().any(|a| a == "--check");
    let input_path = if check_only {
        args.get(2).unwrap_or_else(|| {
            eprintln!("Usage: rtcc --check <input.rtcc>");
            process::exit(1);
        })
    } else {
        &args[1]
    };

    let source = match std::fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{input_path}`: {e}");
            process::exit(1);
        }
    };

    // Lex
    let (tokens, lex_diags) = Lexer::new(&source).lex();
    if !lex_diags.is_empty() {
        render_diagnostics(&source, input_path, &lex_diags);
        process::exit(1);
    }

    // Parse
    let (program, parse_diags) = Parser::new(tokens).parse();
    if !parse_diags.is_empty() {
        render_diagnostics(&source, input_path, &parse_diags);
        process::exit(1);
    }

    // Type check
    let registry = Registry::new();
    let type_diags = TypeChecker::new(registry).check(&program);
    if !type_diags.is_empty() {
        render_diagnostics(&source, input_path, &type_diags);
        if type_diags
            .iter()
            .any(|d| d.kind == rtcc::diagnostics::DiagnosticKind::Error)
        {
            process::exit(1);
        }
    }

    if check_only {
        eprintln!("OK: no errors found");
        return;
    }

    // Generate
    let output = CodeGen::generate(&program);
    println!("{}", output);

    // Write output
    // let output_path = if args.len() > 2 && !check_only {
    //     args[2].clone()
    // } else {
    //     input_path
    //         .strip_suffix(".rtcc")
    //         .unwrap_or(input_path)
    //         .to_string()
    //         + ".rc"
    // };

    // match std::fs::write(&output_path, &output) {
    //     Ok(()) => {
    //         eprintln!("wrote {output_path}");
    //     }
    //     Err(e) => {
    //         eprintln!("error: cannot write `{output_path}`: {e}");
    //         process::exit(1);
    //     }
    // }
}
