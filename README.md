# Awakelion Viewer

A lightweight real-time log viewer.

## Usage

### Method 1: Build and Run Locally (Recommended for Development)

You can build the Docker images locally from the source code.

1.  Run with Docker Compose:

    ```bash
    docker compose up --build
    ```

    This will build the `server` and `viewer` images locally and start the services.
    - Server: host `1234` -> container `1234`
    - Viewer: host `5173` -> container `80` (open http://localhost:5173)

### Method 2: Use Pre-built Images from Docker Hub

If you have pushed your images to Docker Hub (see instructions below), you or others can deploy without building from source.

**Prerequisite:** Ensure images are pushed to Docker Hub as `<your_username>/awakelion-server` and `<your_username>/awakelion-viewer`.

1.  Create a `docker-compose.hub.yml` (or modify the existing one) like this repo [one](./docker-compose.yml).

2.  Run the application:

    ```bash
    docker compose -f docker-compose.hub.yml up -d
    ```

## TODO

- [ ] support multi client management, you can check logs or topics from different clients at the same time.
