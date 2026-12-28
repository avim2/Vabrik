// The speech engine (whisper.cpp) brings 2,000 programs for the graphics card, 53 MB of them, and uses some sixty. They are kept packed, in
// blocks of about 1 MB, by what Windows itself has for that (cabinet.dll, LZMS): 6 MB. A block is unpacked when one of its programs is needed,
// which takes about 5 ms. speech-pack.cmake puts this into the generator that writes the programs down, and into the place that hands them on.
#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>
#pragma comment(lib, "Cabinet.lib")
// (named here, not by windows.h: its macros would reach into the engine's own source)
extern "C" {
__declspec(dllimport) int __stdcall CreateCompressor(unsigned long algorithm, void * own, void ** made);
__declspec(dllimport) int __stdcall SetCompressorInformation(void * c, int what, const void * value, size_t size);
__declspec(dllimport) int __stdcall Compress(void * c, const void * from, size_t from_size, void * to, size_t to_size, size_t * written);
__declspec(dllimport) int __stdcall CloseCompressor(void * c);
__declspec(dllimport) int __stdcall CreateDecompressor(unsigned long algorithm, void * own, void ** made);
__declspec(dllimport) int __stdcall Decompress(void * d, const void * from, size_t from_size, void * to, size_t to_size, size_t * written);
__declspec(dllimport) int __stdcall CloseDecompressor(void * d);
}

/// where a program for the card is: in which block, and where in it
struct vabrik_shader {
    const unsigned char * block;
    uint32_t packed, size, at;
};

/// the program itself, `size` bytes of it
inline std::vector<uint32_t> vabrik_unpack(const void * shader, size_t size) {
    const vabrik_shader & s = *static_cast<const vabrik_shader *>(shader);
    std::vector<unsigned char> all(s.size);
    void * d = nullptr;
    size_t n = 0;
    const bool ok = CreateDecompressor(5, nullptr, &d) && Decompress(d, s.block, s.packed, all.data(), all.size(), &n);
    if (d) {
        CloseDecompressor(d);
    }
    if (!ok || n != s.size || s.at + size > n) {
        throw std::runtime_error("a program of the speech engine could not be unpacked");
    }
    std::vector<uint32_t> out((size + 3) / 4);
    std::memcpy(out.data(), all.data() + s.at, size);
    return out;
}

/// the generator's side: takes one program after the other and writes blocks down
struct vabrik_packer {
    struct one { std::string name; size_t at, size; };
    std::string raw;
    std::vector<one> in;
    int blocks = 0;
    void add(const std::string & name, const std::string & data, std::stringstream & src) {
        in.push_back({name, raw.size(), data.size()});
        raw += data;
        if (raw.size() >= (1u << 20)) {
            flush(src);
        }
    }
    void flush(std::stringstream & src) {
        if (in.empty()) {
            return;
        }
        std::vector<unsigned char> to(raw.size() + 65536);
        void * c = nullptr;
        size_t n = 0;
        // (one stretch for all of it; the packer takes nothing under 32 KB)
        const uint32_t whole = (uint32_t) (raw.size() < (1u << 20) ? (1u << 20) : raw.size());
        if (!CreateCompressor(5, nullptr, &c) || !SetCompressorInformation(c, 1, &whole, sizeof whole) || !Compress(c, raw.data(), raw.size(), to.data(), to.size(), &n)) {
            fprintf(stderr, "speech-pack: the programs for the card could not be packed\n");
            exit(1);
        }
        CloseCompressor(c);
        src << "static const unsigned char vabrik_block_" << blocks << "[" << n << "] = {\n";
        for (size_t i = 0; i < n; ++i) {
            src << (int) to[i] << ((i + 1) % 32 == 0 ? ",\n" : ",");
        }
        src << "\n};\n";
        for (const one & o : in) {
            src << "const uint64_t " << o.name << "_len = " << o.size << ";\n";
            src << "const vabrik_shader " << o.name << "_data[1] = {{vabrik_block_" << blocks << ", " << n << "u, " << raw.size() << "u, " << o.at << "u}};\n";
        }
        src << "\n";
        blocks++;
        raw.clear();
        in.clear();
    }
};
