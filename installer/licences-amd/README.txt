AMD's maths libraries that come with Vabrik, for graphics cards of the RX 7000 family, and their licences

They are unchanged files of ROCm 10.0, which AMD built from https://github.com/ROCm/rocm-libraries at commit
8d1ae90eff7d022f26019ec55b2ec6a7674b3112 (19 August 2026). The texts beside this file are the LICENSE.md files of that commit.
All of them allow the libraries to be used and passed on, also in a product, as long as these texts come along.

  bin\hipblas.dll        hipBLAS 3.6     hipblas.txt      MIT, with parts under the licence of LAPACK (BSD)
  bin\libhipblaslt.dll   hipBLASLt 1.4   hipblaslt.txt    MIT
  bin\origami.dll        Origami         origami.txt      MIT
  bin\rocblas.dll        rocBLAS 5.6     rocblas.txt      MIT, with parts under BSD licences and the licence of LLVM (MIT)
  bin\rocblas\library    its kernels     tensile.txt      MIT (made with Tensile), and rocblas.txt
  bin\rocsolver.dll      rocSOLVER 3.36  rocsolver.txt    BSD, with parts of LAPACK and MAGMA (BSD); rocprim.txt (MIT) for rocPRIM in it

Small libraries of others are compiled into them: msgpack-cxx (Boost Software License 1.0) in hipBLASLt and rocBLAS, zlib by Jean-loup
Gailly and Mark Adler (zlib licence) in hipBLASLt, {fmt} by Victor Zverovich (MIT) in rocSOLVER. Their licences ask for no text beside a
compiled program; they are named here because they are somebody's work.
