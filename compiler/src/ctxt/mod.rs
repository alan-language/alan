pub mod debug;
pub mod emit;
pub mod errors;
pub mod opt;
pub mod source_map;

use crate::{
    codegen::llvm::{CodeGenerator, CodegenResults}, ctxt::{
        debug::DebugOptions, emit::Emit, errors::CompileError, opt::OptLevel, source_map::{FileId, SourceMap},
    }, flow::ControlFlowAnalyser, lex::Lexer, link::{LinkResults, Linkage, Linker}, parse::{Parser, ast}, repr::ReprChecker, resolve::{ResolveResults, Resolver}, tycheck::{TypeCheckResults, TypeChecker}, util::NoHashMap,
};
use inkwell::{
    context::Context,
    targets::{
        CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine, TargetTriple,
    },
};
use nohash_hasher::BuildNoHashHasher;
use std::{
    fs::{self}, path::{Path, PathBuf}, time::Instant,
};

/// Defines compilation's input data
pub struct CompileInput {
    pub files: Vec<PathBuf>,
    pub linker: Linker,
    pub linker_flags: Vec<String>,
    pub optlevel: OptLevel,
    pub emits: Vec<emit::Emit>,
    pub target: Option<String>,
    pub dbg_opts: DebugOptions,
}

/// Defines single compilation context that lives
/// during the compilation process and can't live less.
pub struct CompileCtxt {
    pub input: CompileInput,
    pub source_map: SourceMap,
}

impl CompileCtxt {
    pub fn new(input: CompileInput) -> Self {
        Self {
            input,
            source_map: SourceMap::new(),
        }
    }

    fn read(&mut self) -> Result<Vec<FileId>, CompileError> {
        let mut ids = Vec::new();

        for file in &self.input.files {
            {
                let text = fs::read_to_string(file)?;
                // Safety: `read_to_string` guaralanees that path has file name
                let name = file.file_name().unwrap().to_string_lossy().to_string();
                ids.push(self.source_map.insert(name, text))
            }
        }

        Ok(ids)
    }

    fn parse(&mut self, files: Vec<FileId>) -> Result<NoHashMap<FileId, ast::File>, CompileError> {
        let time_before = Instant::now();
        let mut lines_counter: u64 = 0;
        let mut result = NoHashMap::with_hasher(BuildNoHashHasher::new());

        for file_id in files {
            let source = self.source_map.get(file_id);
            let lines_processed = source.inner().lines().count();
            let lexer = Lexer::new(self, file_id, source.inner());
            let mut parser = Parser::new(self, file_id, lexer)?;

            lines_counter += lines_processed as u64;
            result.insert(file_id, parser.file(file_id)?);
        }

        if self.input.dbg_opts.print_timings {
            let time_elapsed = time_before.elapsed().as_secs_f64();
            println!("Parsed {} lines in {}s", lines_counter, time_elapsed);
        }

        Ok(result)
    }

    fn resolve(&mut self, files: Vec<ast::File>) -> Result<ResolveResults, CompileError> {
        let time_before = Instant::now();
        let files_amount = files.len();

        let resolver = Resolver::new(self);
        let result = resolver.resolve(files)?;

        if self.input.dbg_opts.print_timings {
            let time_elapsed = time_before.elapsed().as_secs_f64();
            println!("Resolved {} files in {}s", files_amount, time_elapsed);
        }

        Ok(result)
    }

    fn typecheck(
        &mut self,
        resolve_results: ResolveResults,
    ) -> Result<TypeCheckResults, CompileError> {
        let time_before = Instant::now();
        let decls_amount = resolve_results.program.declarations.len();

        let type_checker = TypeChecker::new(self, &resolve_results.builtins);
        let result = type_checker.check_program(resolve_results.program)?;

        if self.input.dbg_opts.print_timings {
            let time_elapsed = time_before.elapsed().as_secs_f64();
            println!(
                "Typechecked {} declarations in {}s",
                decls_amount, time_elapsed
            );
        }

        Ok(result)
    }

    fn flow_analyse(&mut self, typecheck_results: &TypeCheckResults) -> Result<(), CompileError> {
        let mut analyser = ControlFlowAnalyser::new(self, &typecheck_results.types_table);
        analyser.analyze(&typecheck_results.tir)?;

        Ok(())
    }

    fn check_repr(&mut self, typecheck_results: &TypeCheckResults) -> Result<(), CompileError> {
        let checker = ReprChecker::new(self, &typecheck_results.types_table);
        checker.check()?;

        Ok(())
    }

    fn codegen<'llvm>(
        &mut self,
        typecheck_results: TypeCheckResults,
        ctxt: &'llvm Context,
    ) -> Result<CodegenResults<'llvm>, CompileError> {
        Target::initialize_all(&InitializationConfig::default());

        let target_triple = self
            .input
            .target
            .as_ref()
            .map(|x| TargetTriple::create(x))
            .unwrap_or_else(|| TargetMachine::get_default_triple());

        let target = Target::from_triple(&target_triple)?;
        let target_machine = target
            .create_target_machine(
                &target_triple,
                "generic",
                "",
                self.input.optlevel.into(),
                RelocMode::PIC,
                CodeModel::Default,
            )
            .unwrap();
        let target_data = target_machine.get_target_data();

        let code_generator =
            CodeGenerator::new(ctxt, "test", &typecheck_results.types_table, target_data);
        let module = code_generator.lower_program(typecheck_results.tir)?;

        module.verify()?;

        let results = CodegenResults {
            machine: target_machine,
            module,
        };

        Ok(results)
    }

    fn link<'llvm>(
        &mut self,
        codegen_results: CodegenResults<'llvm>,
    ) -> Result<LinkResults, CompileError> {
        let linkage = Linkage::new(
            self.input.linker,
            codegen_results.module,
            codegen_results.machine,
        );

        Ok(linkage.link(&self.input.linker_flags)?)
    }

    fn emit_object<'llvm>(
        &self,
        file_path: &Path,
        codegen_results: &CodegenResults<'llvm>,
    ) -> Result<(), CompileError> {
        let obj_path = PathBuf::from(&file_path);

        codegen_results.machine.write_to_file(
            &codegen_results.module,
            FileType::Object,
            &obj_path,
        )?;

        Ok(())
    }

    fn emit_assembly<'llvm>(
        &self,
        file_path: &Path,
        codegen_results: &CodegenResults<'llvm>,
    ) -> Result<(), CompileError> {
        let obj_path = PathBuf::from(&file_path);

        codegen_results.machine.write_to_file(
            &codegen_results.module,
            FileType::Assembly,
            &obj_path,
        )?;

        Ok(())
    }

    pub fn compile(&mut self) -> Result<(), CompileError> {
        if self.input.dbg_opts.print_files {
            println!("Files: {:#?}", self.input.files);
        }

        let files = self.read()?;
        let ast = self.parse(files)?;

        if self.input.dbg_opts.print_ast {
            for (file_id, ast) in &ast {
                println!(
                    "== AST for file: {:?}",
                    self.source_map.get(*file_id).name()
                );
                println!("{ast:#?}");
            }
        }

        let resolve_results = self.resolve(ast.into_values().collect())?;

        if self.input.dbg_opts.print_hir {
            println!("{:#?}", resolve_results.program);
        }

        let typecheck_results = self.typecheck(resolve_results)?;

        if self.input.dbg_opts.print_tir {
            println!("{:#?}", typecheck_results.tir);
        }

        self.flow_analyse(&typecheck_results)?;
        self.check_repr(&typecheck_results)?;

        let ctxt = Context::create();
        let codegen_results = self.codegen(typecheck_results, &ctxt)?;

        if !self.input.emits.is_empty() {
            for emit in &self.input.emits {
                match emit {
                    Emit::Asm { output_path} => {
                        let filename = output_path.clone().unwrap_or_else(|| {
                            PathBuf::from(format!("{}.s", codegen_results.module.get_name().to_string_lossy()))
                        });

                        self.emit_assembly(&filename, &codegen_results)?
                    }
                    Emit::Obj { output_path} => {
                        let filename = output_path.clone().unwrap_or_else(|| {
                            PathBuf::from(format!("{}.o", codegen_results.module.get_name().to_string_lossy()))
                        });

                        self.emit_object(&filename, &codegen_results)?
                    }
                    Emit::Ir { output_path}=> {
                        let filename = output_path.clone().unwrap_or_else(|| {
                            PathBuf::from(format!("{}.ll", codegen_results.module.get_name().to_string_lossy()))
                        });

                        codegen_results.module.print_to_file(&filename)?;
                    }
                };
            }
        } else {
            self.link(codegen_results)?;
        }

        // todo!()
        Ok(())
    }
}
