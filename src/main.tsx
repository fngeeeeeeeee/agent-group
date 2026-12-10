import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import ThemeRoot from "./ui/ThemeRoot";
import "./styles/astryx.css";
import "./styles/app.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ThemeRoot>
      <App />
    </ThemeRoot>
  </React.StrictMode>,
);
