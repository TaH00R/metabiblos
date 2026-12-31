import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { Library } from "./Library.tsx";
import { Workspace } from "./Workspace.tsx";
import "./studio.css";

function App() {
  const [hash, setHash] = useState(location.hash);
  useEffect(() => {
    const update = () => setHash(location.hash);
    addEventListener("hashchange", update);
    return () => removeEventListener("hashchange", update);
  }, []);
  const [, id, tab] = /^#\/book\/([\w-]+)(?:\/(\w+))?$/.exec(hash) ?? [];
  return id ? <Workspace key={id} id={id} tab={tab ?? "edit"} /> : <Library />;
}

const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
