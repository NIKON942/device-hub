import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { connect } from "./api";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root is missing");

const api = await connect();
createRoot(root).render(
  <StrictMode>
    <App api={api} />
  </StrictMode>,
);
