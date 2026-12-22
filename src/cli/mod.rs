use crate::{
    ctxt::{
        CompileCtxt, CompileInput, debug::DebugOptions, emit, errors::CompileError, opt::OptLevel,
    }, link::Linker,
};
use clap::{Parser, ValueEnum};
use std::path::PathBuf;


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
    
    #[arg(long, value_delimiter=',', help = "A list of types of output for the compiler to emit")]
    emit: Option<Vec<emit::EmitKind>>,
    
    #[arg(long, help = "A target for which program will be compiled to")]
    target: Option<String>,

    #[arg(long, value_delimiter=',', required = false, help = "A list of inner structures to print when file is being compiled")]
    print_inner: Vec<PrintInnerArg>,

    #[arg(short('o'))]
    output: Option<PathBuf>
}

pub fn run() {
    let args = Args::parse();

    let optlevel = match OptLevel::try_from(args.optlevel) {
        Ok(ol) => ol,
        Err(e) => {
            let err = CompileError::from(e);
            let report: miette::Report = err.into();

            eprintln!("{report:?}");
            
            return;
        }
    };

    let dbg_opts = DebugOptions {
        print_files: args.print_inner.contains(&PrintInnerArg::Files),
        print_ast: args.print_inner.contains(&PrintInnerArg::Ast),
        print_hir: args.print_inner.contains(&PrintInnerArg::Hir),
        print_tir: args.print_inner.contains(&PrintInnerArg::Tir),
        print_timings: args.print_inner.contains(&PrintInnerArg::Timings),
    };

    let mut ctxt = CompileCtxt::new(CompileInput {
        files: args.files,
        linker: args.linker.unwrap_or(Linker::Mold),
        linker_flags: args.linker_flags,
        optlevel,
        emit: args.emit,
        target: args.target,
        dbg_opts,
        output_path: args.output
    });

    if let Err(err) = ctxt.compile() {
        let report: miette::Report = err.into();

        eprintln!("{report:?}");
    }
}
