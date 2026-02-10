set_project("Awakelion-Viewer")
set_description("Viewer for logger, topic monitor and so on.")
set_version("1.0.0")
set_xmakever("2.9.8")
set_license("Apache-2.0")

set_defaultplat("linux")
set_languages("c11", "c++20")

add_rules("mode.debug", "mode.release")
if is_mode("debug") then
    set_symbols("debug")
    set_optimize("none")
    add_cxflags("-g")
elseif is_mode("release") then
    set_optimize("fastest")
    add_cxflags("-march=native")
    add_cxflags("-w")
end

add_requires("openssl", {system = true})
add_requires("ixwebsocket v11.4.6")

namespace("fosu-awakelion")
    -- server
    target("awakelion-viewer-server")
        set_kind("binary")
        set_default(false)
        add_includedirs("server")
        add_includedirs("3rdparty")
        add_files("server/*.cpp")

        -- dependencies
        add_packages("ixwebsocket", {public = true})
namespace_end() -- namespace fosu-awakelion
