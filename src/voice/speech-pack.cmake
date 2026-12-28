# Runs at the start of the speech engine's own build (.cargo/config.toml names it as CMAKE_PROJECT_INCLUDE; whisper-rs-sys hands that on).
# It changes two files of the engine's source in the build folder, never in the crate: see speech-pack.hpp. A version of the engine that no longer
# has these places stops the build here, so that nobody ships half of it.
if(NOT WIN32)
    return()
endif()
set(_vk "${CMAKE_SOURCE_DIR}/ggml/src/ggml-vulkan")
if(NOT EXISTS "${_vk}/ggml-vulkan.cpp")
    return()
endif()
file(TO_CMAKE_PATH "${CMAKE_CURRENT_LIST_DIR}/speech-pack.hpp" _hpp)

function(vabrik_change file)
    file(READ "${file}" text)
    if(text MATCHES "vabrik_")
        return()
    endif()
    list(LENGTH ARGN n)
    set(i 1)
    while(i LESS ARGC)
        math(EXPR j "${i} + 1")
        set(old "${ARGV${i}}")
        set(new "${ARGV${j}}")
        string(FIND "${text}" "${old}" at)
        string(FIND "${text}" "${old}" last REVERSE)
        if(at EQUAL -1 OR NOT at EQUAL last)
            message(FATAL_ERROR "speech-pack.cmake: ${file} has changed, this is not there exactly once: ${old}")
        endif()
        string(REPLACE "${old}" "${new}" text "${text}")
        math(EXPR i "${i} + 2")
    endwhile()
    file(WRITE "${file}" "${text}")
    message(STATUS "speech-pack: ${file}")
endfunction()

vabrik_change("${_vk}/vulkan-shaders/vulkan-shaders-gen.cpp"
    [==[#include <iostream>
]==] "#include \"${_hpp}\"
#include <iostream>
"
    [==[    hdr << "#include <cstdint>\n\n";
]==] "    hdr << \"#include <cstdint>\\n#include \\\"${_hpp}\\\"\\n\\n\";
"
    [==[        hdr << "extern const unsigned char " << name << "_data[];\n\n";
]==] [==[        hdr << "extern const vabrik_shader " << name << "_data[1];\n\n";
]==]
    [==[    std::sort(shader_fnames.begin(), shader_fnames.end());
]==] [==[    vabrik_packer packer;
    std::sort(shader_fnames.begin(), shader_fnames.end());
]==]
    [==[            src << "const uint64_t " << name << "_len = " << data.size() << ";\n";
            src << "const unsigned char " << name << "_data[" << data.size() << "] = {\n" << std::hex;
            auto bytes = reinterpret_cast<const uint8_t*>(data.data());
            for (size_t i = 0; i < data.size(); ++i) {
                src << "0x" << static_cast<int>(bytes[i]) << ",";
                if ((i + 1) % 12 == 0) src << "\n";
            }
            src << std::dec << "\n};\n\n";
]==] [==[            packer.add(name, data, src);
]==]
    [==[    std::string suffixes[2] = {"_f32", "_f16"};
]==] [==[    packer.flush(src);

    std::string suffixes[2] = {"_f32", "_f16"};
]==])
vabrik_change("${_vk}/ggml-vulkan.cpp"
    [==[#include "ggml-vulkan-shaders.hpp"
]==] [==[#include "ggml-vulkan-shaders.hpp" // vabrik_unpack
]==]
    [==[    vk::ShaderModuleCreateInfo shader_module_create_info({}, spv_size, reinterpret_cast<const uint32_t *>(spv_data));
]==] [==[    const std::vector<uint32_t> spv = vabrik_unpack(spv_data, spv_size);
    vk::ShaderModuleCreateInfo shader_module_create_info({}, spv_size, spv.data());
]==])
