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

#ifndef SERVER__WEBSOCKET_SERVER_HPP
#define SERVER__WEBSOCKET_SERVER_HPP

#include <memory>
#include <string_view>

#include <ixwebsocket/IXWebSocketServer.h>

namespace aw_logger {
class WebSocketServer {
public:
    WebSocketServer(int port = 1234, std::string_view host = "0.0.0.0");
    ~WebSocketServer();

    WebSocketServer(const WebSocketServer&) = delete;
    WebSocketServer(WebSocketServer&&) = delete;
    WebSocketServer& operator=(const WebSocketServer&) = delete;
    WebSocketServer& operator=(WebSocketServer&&) = delete;

    [[nodiscard]] bool run();

private:
    ix::WebSocketServer wss_;

    void on_client_message(
        const std::shared_ptr<ix::ConnectionState>& connection_state,
        ix::WebSocket& websocket,
        const ix::WebSocketMessagePtr& message
    );
};
} // namespace aw_logger

#endif // SERVER__WEBSOCKET_SERVER_HPP
