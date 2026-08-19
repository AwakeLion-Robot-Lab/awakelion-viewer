set_project("Awakelion-Viewer")
set_description("Lightweight real-time log viewer.")
set_version("1.0.0")
set_xmakever("2.9.8")
set_license("Apache-2.0")
set_defaultplat("linux")
set_languages("c++20")

add_rules("mode.debug", "mode.release")
if is_mode("debug") then
    set_symbols("debug")
    set_optimize("none")
    add_cxflags("-g")
elseif is_mode("release") then
    set_optimize("fastest")
end

add_requires("openssl", {system = true})
add_requires("ixwebsocket v11.4.6", {configs = {ssl = "openssl", use_tls = false}})

namespace("fosu-awakelion")
    -- server
    target("awakelion-viewer-server")
        set_kind("binary")
        set_default(false)
        set_warnings("allextra", "error")
        add_includedirs("server")
        add_files("server/*.cpp")

        -- dependencies
        add_packages("ixwebsocket", {public = true})

    target("awakelion-viewer-server-test")
        set_kind("binary")
        set_default(false)
        set_warnings("allextra", "error")
        add_includedirs("server")
        add_files("test/websocket_server_test.cpp", "server/websocket_server.cpp")
        add_packages("ixwebsocket")
namespace_end() -- namespace fosu-awakelion
