# Node.js TypeScript WebTransport Example

This module implements a WebTransport client and server in Node.js using TypeScript. It complies with the standard W3C WebTransport API guidelines.

---

## Prerequisites
*   Node.js v20.x or higher installed.

---

## Code Structure
*   **[`src/client.ts`](file:///home/ash/Projects/wt-bahn/node-example/src/client.ts)**: Implements all 9 test cases in TypeScript using the standard WebTransport stream/datagram readable and writable interfaces.
*   **[`src/server.ts`](file:///home/ash/Projects/wt-bahn/node-example/src/server.ts)**: Configures the HTTP/3 WebTransport server and registers handles for the `/case/*` endpoints.

---

## Setup & Type Checking

To compile the TypeScript source files and verify type correctness:

1.  Install dependencies:
    ```bash
    npm install
    ```
2.  Compile the TypeScript files to JS:
    ```bash
    npm run build
    ```

The compiled files will be output to the `dist/` folder:
*   `dist/client.js`
*   `dist/server.js`
