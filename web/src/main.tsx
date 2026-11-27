import { createRoot } from "react-dom/client";
import { PokerTable } from "./poker_table/PokerTable";
import "./poker_table/table.css";

createRoot(document.getElementById("root")!).render(<PokerTable />);
