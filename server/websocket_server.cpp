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

#include "websocket_server.hpp"

#include <iostream>
#include <string>

namespace aw_logger {
WebSocketServer::WebSocketServer(const int port, const std::string_view host):
    wss_(port, std::string(host))
{}

WebSocketServer::~WebSocketServer()
{
    wss_.stop();
}

bool WebSocketServer::run()
{
    wss_.setOnClientMessageCallback([this](
                                        const std::shared_ptr<ix::ConnectionState> connection_state,
                                        ix::WebSocket& websocket,
                                        const ix::WebSocketMessagePtr& message
                                    ) { on_client_message(connection_state, websocket, message); });

    const auto [success, error_message] = wss_.listen();
    if (!success)
    {
        std::cerr << "websocket server listen failed: " << error_message << std::endl;
        return false;
    }

    wss_.start();
    std::cout << "websocket server listening on " << wss_.getHost() << ':' << wss_.getPort()
              << std::endl;
    wss_.wait();
    return true;
}

void WebSocketServer::on_client_message(
    const std::shared_ptr<ix::ConnectionState>& connection_state,
    ix::WebSocket& websocket,
    const ix::WebSocketMessagePtr& message
)
{
    switch (message->type)
    {
        case ix::WebSocketMessageType::Open:
            std::cout << "received new connection from " << connection_state->getRemoteIp()
                      << " (ID: " << connection_state->getId() << ')' << std::endl;
            break;
        case ix::WebSocketMessageType::Close:
            std::cout << "connection closed (ID: " << connection_state->getId() << ')' << std::endl;
            break;
        case ix::WebSocketMessageType::Error:
            std::cerr << "websocket error: " << message->errorInfo.reason << std::endl;
            break;
        case ix::WebSocketMessageType::Message:
            for (const auto& client: wss_.getClients())
            {
                if (client.get() == &websocket)
                {
                    continue;
                }

                if (message->binary)
                {
                    client->sendBinary(message->str);
                }
                else
                {
                    client->sendUtf8Text(message->str);
                }
            }
            break;
        default:
            break;
    }
}
} // namespace aw_logger
