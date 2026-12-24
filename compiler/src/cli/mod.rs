use crate::{
    cli::key_value::KeyValue, ctxt::{
        CompileCtxt, CompileInput, debug::DebugOptions, emit::Emit, errors::{ArgumentError, CompileError}, opt::OptLevel,
    }, link::Linker,
};
use clap::{Parser, ValueEnum};
use std::path::PathBuf;

pub mod key_value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum PrintInnerArg {
    Ast,
    Hir,
    Tir,

    Files,
    Timings,
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(required = true)]
    files: Vec<PathBuf>,

    #[arg(short, long)]
    linker: Option<Linker>,

    #[arg(long, num_args = 1.., allow_hyphen_values = true)]
    linker_flags: Vec<String>,

    #[arg(short('O'), default_value_t = '0')]
    optlevel: char,

    #[arg(
        long,
        value_delimiter = ',',
        help = "A list of types of output for the compiler to emit"
    )]
    emit: Option<Vec<KeyValue>>,

    #[arg(long, help = "A target for which program will be compiled to")]
    target: Option<String>,

    #[arg(
        long,
        value_delimiter = ',',
        required = false,
        help = "A list of inner structures to print when file is being compiled"
    )]
    print_inner: Vec<PrintInnerArg>,
}

pub fn run() {
    let args = Args::parse();

    let optlevel = match OptLevel::try_from(args.optlevel) {
        Ok(ol) => ol,
        Err(e) => {
            let err = CompileError::from(e);
            let report: miette::Report = err.into();

            eprintln!("{report:?}");

            std::process::exit(1);
        }
    };

    let dbg_opts = DebugOptions {
        print_files: args.print_inner.contains(&PrintInnerArg::Files),
        print_ast: args.print_inner.contains(&PrintInnerArg::Ast),
        print_hir: args.print_inner.contains(&PrintInnerArg::Hir),
        print_tir: args.print_inner.contains(&PrintInnerArg::Tir),
        print_timings: args.print_inner.contains(&PrintInnerArg::Timings),
    };

    let emit_opts: Vec<Emit> = args
        .emit
        .unwrap_or_default()
        .into_iter()
        .map(|KeyValue { key, value }| {
            let output_path = value.map(PathBuf::from);

            match key.as_str() {
                "asm" => Emit::Asm { output_path },
                "obj" => Emit::Obj { output_path },
                "ir" => Emit::Ir { output_path },
                _ => {
                    let report: miette::Report = ArgumentError::InvalidEmitKind(key).into();

                    eprintln!("{report}");

                    std::process::exit(1);
                }
            }
        })
        .collect();

    let mut ctxt = CompileCtxt::new(CompileInput {
        files: args.files,
        linker: args.linker.unwrap_or(Linker::Mold),
        linker_flags: args.linker_flags,
        optlevel,
        emits: emit_opts,
        target: args.target,
        dbg_opts,
    });

    if let Err(err) = ctxt.compile() {
        let report: miette::Report = err.into();

        eprintln!("{report:?}");

        std::process::exit(1);
    }
}
