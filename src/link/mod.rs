pub mod errors;

use crate::link::errors::LinkError;
use inkwell::{
    module::Module,
    targets::{FileType, TargetMachine},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub type LinkResult<T> = Result<T, LinkError>;

pub struct LinkResults {
    pub path_to_exe: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Linker {
    Clang,
    Mold,
}

pub struct Linkage<'llvm> {
    linker: Linker,
    module: Module<'llvm>,
    machine: TargetMachine,
}

impl<'llvm> Linkage<'llvm> {
    pub fn new(linker: Linker, module: Module<'llvm>, machine: TargetMachine) -> Self {
        Self {
            linker,
            module,
            machine,
        }
    }

    fn prepare_object_file(&mut self) -> LinkResult<PathBuf> {
        let object_file_name = format!("{}.o", self.module.get_name().to_string_lossy());
        let object_file_path = PathBuf::from(&object_file_name);

        self.machine
            .write_to_file(&self.module, FileType::Object, &object_file_path)?;

        Ok(object_file_path)
    }

    fn prepare_output_file_path(&mut self) -> PathBuf {
        let output_file_name = self.module.get_name().to_string_lossy();

        PathBuf::from(output_file_name.to_string())
    }

    fn link_clang(
        &mut self,
        object_file: &Path,
        output_file: PathBuf,
        flags: &[String],
    ) -> LinkResult<LinkResults> {
        let ok = Command::new("clang")
            .arg(object_file)
            .args(flags)
            .args(["-o", &output_file.to_string_lossy()])
            .status()?
            .success();

        if ok {
            Ok(LinkResults {
                path_to_exe: output_file,
            })
        } else {
            Err(LinkError::Clang)
        }
    }

    fn link_mold(
        &mut self,
        object_file: &Path,
        output_file: PathBuf,
        flags: &[String],
    ) -> LinkResult<LinkResults> {
        let ok = Command::new("clang")
            .arg("-fuse-ld=mold")
            .arg(&object_file)
            .args(flags)
            .args(["-o", &output_file.to_string_lossy()])
            .status()?
            .success();

        if ok {
            Ok(LinkResults {
                path_to_exe: output_file,
            })
        } else {
            Err(LinkError::Clang)
        }
    }

    pub fn link(mut self, flags: &[String], output_file: Option<&Path>) -> LinkResult<LinkResults> {
        let object_file = self.prepare_object_file()?;
        let output_file = output_file
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.prepare_output_file_path());

        eprintln!("{output_file:?}");

        match self.linker {
            Linker::Clang => self.link_clang(&object_file, output_file, flags),
            Linker::Mold => self.link_mold(&object_file, output_file, flags),
        }
    }
}
