// Copyright 2025 siyiovo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

#include <cstdlib>
#include <exception>
#include <iostream>
#include <string>

#include "websocket_server.hpp"

int main(int argc, char** argv)
{
    int port = 1234;
    const std::string host = argc > 2 ? argv[2] : "0.0.0.0";

    try
    {
        if (argc > 1)
        {
            port = std::stoi(argv[1]);
        }
    } catch (const std::exception& error)
    {
        std::cerr << "invalid port: " << error.what() << std::endl;
        return EXIT_FAILURE;
    }

    if (port < 1 || port > 65535)
    {
        std::cerr << "port must be between 1 and 65535" << std::endl;
        return EXIT_FAILURE;
    }

    aw_logger::WebSocketServer server(port, host);
    return server.run() ? EXIT_SUCCESS : EXIT_FAILURE;
}
