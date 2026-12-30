import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { GuestLiveWallApp } from "./components/GuestLiveWallApp";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const isLiveWallWindow = params.get("view") === "live-wall";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isLiveWallWindow ? <GuestLiveWallApp /> : <App />}
  </React.StrictMode>
);
