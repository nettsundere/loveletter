# Dot-sourced by the scripts that build in the Windows VM: it puts cargo,
# rustup and llvm-mingw on PATH and names the linker for each Windows target.
# A session that SSH opens does not read the user's PATH from the registry,
# so the scripts set it themselves rather than rely on what setup wrote there.
# rustc's default linker for these targets is `clang`, which links only for
# the machine that it runs on, so the linker for each target is named.
$env:Path = "$env:USERPROFILE\.cargo\bin;C:\llvm-mingw\bin;$env:Path"
foreach ($arch in @('aarch64', 'x86_64')) {
  Set-Item "env:CARGO_TARGET_$($arch.ToUpper())_PC_WINDOWS_GNULLVM_LINKER" "$arch-w64-mingw32-clang"
}
