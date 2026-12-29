// The six steps from an idea to a cut. session.tab is the screen on show; some screens belong to a step.
export const STEPS = [["open", "Open"], ["look", "Look"], ["check", "Check"], ["ready", "Get ready"], ["send", "Send"], ["follow", "Follow"]];
const PART_OF = { make: "open", tools: "open", machine: "open", limits: "open", standing: "ready" };
export const stepOf = (screen) => PART_OF[screen] ?? screen;
// Screens without the 3D view beside them.
export const ALONE = ["open", "make", "tools", "machine", "limits", "standing"];
