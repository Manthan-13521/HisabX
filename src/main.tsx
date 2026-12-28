import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Toaster } from "react-hot-toast";
import App from "./App";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 1,
      staleTime: 30_000,
      gcTime: 5 * 60_000,
    },
  },
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <App />
      <Toaster
        containerClassName="no-print"
        position="top-right"
        toastOptions={{
          style: {
            background: "#0b1220",
            color: "#f9fafb",
            border: "1px solid #1f2937",
            pointerEvents: "none",
          },
        }}
      />
    </QueryClientProvider>
  </React.StrictMode>
);
