use crate::{
    ctxt::{
        CompileCtxt, CompileInput, emit, errors::{ArgumentError, CompileError}, opt::OptLevel,
    }, link::Linker,
};
use clap::{Parser, value_parser};
use std::path::PathBuf;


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
    
    #[arg(long, help = "A list of types of output for the compiler to emit")]
    emit: Option<Vec<emit::EmitKind>>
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

    let mut ctxt = CompileCtxt::new(CompileInput {
        files: args.files,
        linker: args.linker.unwrap_or(Linker::Mold),
        linker_flags: args.linker_flags,
        optlevel,
        emit: args.emit
    });

    if let Err(err) = ctxt.compile() {
        let report: miette::Report = err.into();

        eprintln!("{report:?}");
    }
}
