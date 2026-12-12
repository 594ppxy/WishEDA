const current = () => eda.dmt_SelectControl.getCurrentDocumentInfo();
const doc = await current();
if (doc?.documentType !== 3 || !doc.tabId) throw Error("Select a PCB tab");
async function checkTab() {
    if ((await current())?.tabId !== doc.tabId) throw Error("Active PCB changed");
}
async function drc() {
    await checkTab();
    const groups = await eda.pcb_Drc.check(true, false, true);
    await checkTab();
    if (!Array.isArray(groups)) throw Error("Missing DRC details");
    return groups;
}
async function board() {
    const parts = await eda.pcb_PrimitiveComponent.getAll();
    await checkTab();
    return {doc, parts: parts.map(p => ({
        id: p.getState_PrimitiveId(), ref: p.getState_Designator(),
        x: p.getState_X(), y: p.getState_Y(), locked: p.getState_PrimitiveLock()
    }))};
}
const {action, plan} = __CLI__.args;
if (action === "board") return await board();
if (action === "drc") return await drc();
if (action === "audit") return {board: await board(), drc: await drc()};
if (["layout", "route", "status"].includes(action)) {
    if (plan.tab !== doc.tabId) throw Error("Wrong PCB");
    const api = eda.pcb_Document;
    if (action === "status") {
        const job = await api.getAutoJobStatus(plan.id);
        if (!job || job.jobId !== plan.id) throw Error("Unknown job");
        await checkTab();
        if (["completed", "failed", "canceled"].includes(job.state)) {
            return {job, after: {board: await board(), drc: await drc()}};
        }
        return {job};
    }
    const before = {board: await board(), drc: await drc()};
    await checkTab();
    const handle = action === "layout"
        ? await api.startAutoLayout()
        : await api.startAutoRouting({existingPrimitiveMode: "keep", optimization: 2});
    if (!handle?.jobId) throw Error("Missing job handle. Inspect editor before retry");
    return {action, tab: doc.tabId, jobId: handle.jobId, before};
}
if (action !== "move" || plan.tab !== doc.tabId) throw Error("Wrong PCB");
const before = await drc();
const locate = async () => (await board()).parts.find(p => p.id === plan.id);
const part = await locate();
if (!part || part.locked !== false || part.x !== plan.x || part.y !== plan.y)
    throw Error("Missing, locked or stale component");
await eda.pcb_PrimitiveComponent.modify(part.id, {x: plan.toX, y: plan.toY});
const moved = await locate();
if (moved?.x !== plan.toX || moved.y !== plan.toY)
    throw Error("Move not verified. Inspect current state before retrying");
return {part, moved, before, after: await drc()};
