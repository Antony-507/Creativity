--!strict
-- Creativity Bridge — Roblox Studio plugin.
--
-- Pairs with the Creativity desktop app on this computer (127.0.0.1 only),
-- polls for validated change batches, applies them inside one
-- ChangeHistoryService recording (so Ctrl+Z in Studio undoes a whole batch)
-- and reports Studio-side changes back. It never executes received text.

local HttpService = game:GetService("HttpService")
local ChangeHistoryService = game:GetService("ChangeHistoryService")
local RunService = game:GetService("RunService")
local StarterGui = game:GetService("StarterGui")
local AssetService = game:GetService("AssetService")
local Selection = game:GetService("Selection")
local AnimationClipProvider = game:GetService("AnimationClipProvider")

-- Plugins also load inside Play-mode DataModels; only the edit DataModel syncs.
if not RunService:IsEdit() then
	return
end

local Protocol = require(script:WaitForChild("Protocol"))
local Schema = require(script:WaitForChild("Schema"))
local Animation = require(script:WaitForChild("Animation"))

local PROTOCOL_VERSION = 1
local DEFAULT_PORT = 34880
local SETTING_PORT = "CreativityBridgePort"

local env = {
	Color3 = Color3,
	UDim = UDim,
	UDim2 = UDim2,
	Vector2 = Vector2,
	Vector3 = Vector3,
	CFrame = CFrame,
	Rect = Rect,
	Enum = Enum,
	Instance = Instance,
	createMesh = function(id: string, collision: any, render: any): any
		return AssetService:CreateMeshPartAsync(Content.fromUri(id), { CollisionFidelity = collision, RenderFidelity = render })
	end,
	-- Animation.lua
	workspace = workspace,
	serverStorage = game:GetService("ServerStorage"),
	replicatedStorage = game:GetService("ReplicatedStorage"),
	wait = task.wait,
	register = function(clip: any): string
		return AnimationClipProvider:RegisterAnimationClip(clip)
	end,
	-- Beside the rig, so both can be seen.
	place = function(clone: any, model: any)
		local _, size = model:GetBoundingBox()
		clone:PivotTo(model:GetPivot() * CFrame.new(size.X + 2, 0, 0))
	end,
}

local studioSessionId = HttpService:GenerateGUID(false)
local containers = { StarterGui = StarterGui, Workspace = workspace }

local state = {
	status = "desconectado", -- desconectado | emparejado | aplicando | en pausa (Play) | reconectando
	token = nil :: string?,
	port = (plugin:GetSetting(SETTING_PORT) :: number?) or DEFAULT_PORT,
	projectId = nil :: string?,
	projectName = "",
	pollMs = 300,
	proto = nil :: any,
	lastBatchId = nil :: string?,
	lastAck = nil :: any,
	animation = nil :: any,
	lastJob = nil :: any,
	applying = false,
	dirty = false,
	dirtyReason = "",
	failures = 0,
}

---------------------------------------------------------------------------
-- UI
---------------------------------------------------------------------------
local toolbar = plugin:CreateToolbar("Creativity")
local button = toolbar:CreateButton("Bridge", "Conectar con Creativity", "")
button.ClickableWhenViewportHidden = true

local widget = plugin:CreateDockWidgetPluginGui(
	"CreativityBridge",
	DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 300, 260, 260, 200)
)
widget.Title = "Creativity Bridge"
button.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)

local root = Instance.new("Frame")
root.Size = UDim2.fromScale(1, 1)
root.BackgroundColor3 = Color3.fromRGB(37, 37, 42)
root.BorderSizePixel = 0
root.Parent = widget
local pad = Instance.new("UIPadding")
pad.PaddingTop, pad.PaddingLeft, pad.PaddingRight = UDim.new(0, 8), UDim.new(0, 8), UDim.new(0, 8)
pad.Parent = root
local list = Instance.new("UIListLayout")
list.Padding = UDim.new(0, 6)
list.SortOrder = Enum.SortOrder.LayoutOrder
list.Parent = root

local order = 0
local function make(class: string, props: { [string]: any }): any
	local inst = Instance.new(class)
	order += 1
	inst.LayoutOrder = order
	inst.Size = UDim2.new(1, 0, 0, 26)
	inst.BackgroundColor3 = Color3.fromRGB(55, 55, 62)
	inst.BorderSizePixel = 0
	if inst:IsA("TextLabel") or inst:IsA("TextBox") or inst:IsA("TextButton") then
		inst.TextColor3 = Color3.fromRGB(235, 235, 240)
		inst.Font = Enum.Font.Gotham
		inst.TextSize = 14
	end
	for k, v in props do
		inst[k] = v
	end
	inst.Parent = root
	return inst
end

local statusLabel = make("TextLabel", { Text = "Estado: desconectado", BackgroundTransparency = 1, TextXAlignment = Enum.TextXAlignment.Left })
local portBox = make("TextBox", { Text = tostring(state.port), PlaceholderText = "Puerto (34880)", ClearTextOnFocus = false })
local codeBox = make("TextBox", { Text = "", PlaceholderText = "Código de emparejamiento (6 dígitos)", ClearTextOnFocus = false })
local connectBtn = make("TextButton", { Text = "Conectar", BackgroundColor3 = Color3.fromRGB(72, 110, 220) })
local disconnectBtn = make("TextButton", { Text = "Desconectar" })
local linkBtn = make("TextButton", { Text = "Vincular mallas seleccionadas" })
local rigBtn = make("TextButton", { Text = "Enviar rig seleccionado" })
local logLabel = make("TextLabel", {
	Text = "",
	Size = UDim2.new(1, 0, 0, 110),
	BackgroundTransparency = 1,
	TextWrapped = true,
	TextXAlignment = Enum.TextXAlignment.Left,
	TextYAlignment = Enum.TextYAlignment.Top,
	TextSize = 12,
})

local logLines: { string } = {}
local function log(msg: string)
	table.insert(logLines, os.date("%H:%M:%S") .. "  " .. msg)
	while #logLines > 8 do
		table.remove(logLines, 1)
	end
	logLabel.Text = table.concat(logLines, "\n")
	print("[Creativity] " .. msg)
end

local function setStatus(s: string)
	state.status = s
	local suffix = if state.projectName ~= "" then (" · " .. state.projectName) else ""
	statusLabel.Text = "Estado: " .. s .. suffix
end

---------------------------------------------------------------------------
-- HTTP (loopback only)
---------------------------------------------------------------------------
local function request(path: string, body: any?): (number, any)
	local ok, res = pcall(function()
		return HttpService:RequestAsync({
			Url = ("http://127.0.0.1:%d%s"):format(state.port, path),
			Method = "POST",
			Headers = {
				["Content-Type"] = "application/json",
				["X-Creativity-Token"] = state.token or "",
			},
			Body = HttpService:JSONEncode(body or {}),
		})
	end)
	if not ok then
		return 0, tostring(res)
	end
	local decoded = nil
	if res.Body and #res.Body > 0 then
		local okJson, value = pcall(function()
			return HttpService:JSONDecode(res.Body)
		end)
		decoded = if okJson then value else res.Body
	end
	return res.StatusCode, decoded
end

---------------------------------------------------------------------------
-- Studio-side change tracking
---------------------------------------------------------------------------
local watched: { RBXScriptConnection } = {}

local function rewatch()
	for _, c in watched do
		c:Disconnect()
	end
	table.clear(watched)
	if not state.proto then return end
	for _, inst in state.proto.registry do
		table.insert(watched, inst.Changed:Connect(function(prop)
			if not state.applying then
				state.dirty = true
				state.dirtyReason = "edición en Studio"
			end
		end))
	end
end

local function sendReport(reason: string)
	if not state.token or not state.proto then return end
	state.proto:scan(containers)
	rewatch()
	local code = request("/v1/report", {
		reason = reason,
		revision = state.proto:revision(),
		snapshot = state.proto:snapshot(),
		duplicates = state.proto.duplicates,
		play_mode = RunService:IsRunning(),
	})
	if code == 200 then
		log("Informado a Creativity: " .. reason)
	end
end

ChangeHistoryService.OnUndo:Connect(function(waypoint)
	if state.token then
		state.dirty = true
		state.dirtyReason = "deshacer: " .. tostring(waypoint)
	end
end)
ChangeHistoryService.OnRedo:Connect(function(waypoint)
	if state.token then
		state.dirty = true
		state.dirtyReason = "rehacer: " .. tostring(waypoint)
	end
end)

---------------------------------------------------------------------------
-- Batches
---------------------------------------------------------------------------
local function ack(batch: any, ok: boolean, revision: number, errors: { any }, code: string?, withSnapshot: boolean)
	local body = {
		batch_id = batch.batch_id,
		ok = ok,
		applied_revision = revision,
		errors = errors,
		code = code,
		snapshot = if withSnapshot then state.proto:snapshot() else nil,
	}
	state.lastBatchId = batch.batch_id
	state.lastAck = body
	request("/v1/ack", body)
end

local function handleBatch(batch: any)
	local proto = state.proto
	-- Retries of an already-handled batch get the same ACK (idempotent).
	if batch.batch_id == state.lastBatchId and state.lastAck then
		request("/v1/ack", state.lastAck)
		return
	end
	if RunService:IsRunning() then
		ack(batch, false, proto:revision(), {}, "paused_play", false)
		setStatus("en pausa (Play)")
		return
	end
	proto:scan(containers)
	local current = proto:revision()
	if batch.base_revision ~= current then
		log(("Lote obsoleto (base %d, Studio %d); reenviando estado"):format(batch.base_revision, current))
		ack(batch, false, current, {}, "stale_base", true)
		return
	end
	local errors = proto:validate(batch)
	if #errors > 0 then
		log("Lote rechazado: " .. errors[1].message)
		ack(batch, false, current, errors, "validation", true)
		return
	end

	setStatus("aplicando")
	-- Meshes load before anything changes: this yields and can fail.
	errors = proto:prepare(batch)
	if #errors > 0 then
		setStatus("emparejado")
		log("Lote rechazado: " .. errors[1].message)
		ack(batch, false, current, errors, "validation", true)
		return
	end
	state.applying = true
	local recording = ChangeHistoryService:TryBeginRecording("Creativity", "Creativity: aplicar cambios")
	local ok, applyErrors = proto:apply(batch)
	if recording then
		ChangeHistoryService:FinishRecording(
			recording,
			if ok then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel
		)
	end
	state.applying = false
	rewatch()
	setStatus("emparejado")

	if ok then
		log(("Aplicado lote: %d operaciones → rev %d"):format(#batch.operations, batch.target_revision))
		ack(batch, true, batch.target_revision, {}, nil, false)
	else
		log("Fallo al aplicar; cambios revertidos: " .. applyErrors[1].message)
		proto:scan(containers)
		ack(batch, false, proto:revision(), applyErrors, "apply_failed", true)
	end
end

---------------------------------------------------------------------------
-- Meshes
---------------------------------------------------------------------------
local function reportMeshes(list: { any }, what: string)
	if not state.token then
		log("Empareja con Creativity primero")
		return
	end
	local found = Protocol.collectMeshes(list)
	if #found == 0 then
		log(what .. ": no hay mallas de Creativity (se llaman cr_…)")
		return
	end
	local code = request("/v1/meshes", { meshes = found })
	log(if code == 200 then ("%s: %d mallas vinculadas"):format(what, #found) else "No se pudieron enviar las mallas")
end

-- Models Creativity uploaded: read their mesh ids without inserting them.
local function resolveModels(ids: { number })
	for _, id in ids do
		local ok, model = pcall(function()
			return AssetService:LoadAssetAsync(id)
		end)
		if ok and model then
			reportMeshes({ model }, "Modelo " .. tostring(id))
			model:Destroy()
		else
			log(("No se pudo leer el modelo %d: %s"):format(id, tostring(model)))
			request("/v1/meshes", { meshes = {}, failed = id })
		end
	end
end

---------------------------------------------------------------------------
-- Images Creativity asks to publish with this Studio session (no API key)
---------------------------------------------------------------------------
local function publishImage(job: any)
	log(("Publicando «%s» (%d×%d)…"):format(job.name, job.width, job.height))
	local ok, res = pcall(function()
		local size = Vector2.new(job.width, job.height)
		local img = AssetService:CreateEditableImage({ Size = size })
		img:WritePixelsBuffer(Vector2.zero, size, Protocol.decodeBase64(job.rgba))
		local result, id = AssetService:CreateAssetAsync(img, Enum.AssetType.Image, { Name = job.name, Description = "Publicada desde Creativity" })
		img:Destroy()
		if result ~= Enum.CreateAssetResult.Success then
			error(tostring(result))
		end
		return id
	end)
	if ok then
		log(("«%s» publicada: rbxassetid://%d"):format(job.name, res))
		request("/v1/image", { hash = job.hash, asset_id = res })
	else
		log(("No se pudo publicar «%s»: %s"):format(job.name, tostring(res)))
		request("/v1/image", { hash = job.hash, error = tostring(res) })
	end
end

---------------------------------------------------------------------------
-- Animation
---------------------------------------------------------------------------
local function sendRig()
	if not state.token then
		log("Empareja con Creativity primero")
		return
	end
	local report, err = state.animation:collectRig(Selection:Get())
	if not report then
		log(tostring(err))
		return
	end
	local code, res = request("/v1/rig", report)
	if code == 200 then
		log(("Rig «%s» enviado: %d uniones"):format(report.model, #report.joints))
	else
		log("No se pudo enviar el rig: " .. (if type(res) == "table" and res.error then res.error else tostring(code)))
	end
end

local function handleAnimation(job: any)
	-- A job whose result got lost is answered again, not run again.
	if not (state.lastJob and state.lastJob.id == job.id) then
		if RunService:IsRunning() then
			state.lastJob = { id = job.id, ok = false, message = "Studio está en Play" }
		else
			local recording = if job.op == "install" then ChangeHistoryService:TryBeginRecording("CreativityAnimation", "Creativity: animación") else nil
			state.lastJob = state.animation:run(job, Selection:Get())
			if recording then
				ChangeHistoryService:FinishRecording(
					recording,
					if state.lastJob.ok then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel
				)
			end
		end
		if not state.lastJob.ok then
			log("Animación: " .. tostring(state.lastJob.message))
		elseif job.op ~= "pose" then
			log("Animación: hecho")
		end
	end
	request("/v1/animation", state.lastJob)
end

---------------------------------------------------------------------------
-- Connection lifecycle
---------------------------------------------------------------------------
local loopId = 0

local function disconnect(notify: boolean)
	loopId += 1
	if notify and state.token then
		request("/v1/disconnect", {})
	end
	state.token = nil
	state.lastBatchId = nil
	state.lastAck = nil
	state.lastJob = nil
	if state.animation then
		state.animation:clear()
	end
	for _, c in watched do
		c:Disconnect()
	end
	table.clear(watched)
	setStatus("desconectado")
end

local function pollLoop(myId: number)
	while loopId == myId and state.token do
		if state.dirty and not state.applying then
			state.dirty = false
			sendReport(state.dirtyReason)
		end
		local code, res = request("/v1/poll", {})
		if loopId ~= myId then break end
		if code == 200 and type(res) == "table" then
			if state.failures > 0 then
				log("Conexión recuperada")
				setStatus("emparejado")
			end
			state.failures = 0
			if res.kind == "batch" then
				handleBatch(res.batch)
			elseif res.kind == "snapshot_request" then
				sendReport("estado solicitado")
			elseif res.kind == "resolve_models" then
				resolveModels(res.asset_ids)
			elseif res.kind == "animation" then
				handleAnimation(res.job)
			elseif res.kind == "upload_image" then
				-- Studio asks the user to confirm; syncing goes on meanwhile.
				task.spawn(publishImage, res.image)
			end
		elseif code == 401 then
			log("Creativity cerró la sesión; vuelve a emparejar")
			disconnect(false)
			break
		else
			state.failures += 1
			if state.failures == 1 then
				log("Creativity no responde; reintentando…")
				setStatus("reconectando")
			end
		end
		local waitMs = if state.failures > 0 then math.min(5000, 500 * state.failures) else state.pollMs
		task.wait(waitMs / 1000)
	end
end

local function connect()
	local port = tonumber(portBox.Text)
	if not port or port < 1 or port > 65535 then
		log("Puerto inválido")
		return
	end
	state.port = port
	plugin:SetSetting(SETTING_PORT, port)
	local code = string.gsub(codeBox.Text, "%s", "")
	if not string.match(code, "^%d%d%d%d%d%d$") then
		log("Escribe el código de 6 dígitos que muestra Creativity")
		return
	end
	disconnect(true)

	-- The project id is only known after pairing, so the managed state is
	-- sent right after (the "conexión" report); Creativity waits for it as
	-- its baseline before planning any batch.
	local status, res = request("/v1/pair", {
		code = code,
		protocol_versions = { PROTOCOL_VERSION },
		studio_session_id = studioSessionId,
		place_name = game.Name,
		place_id = game.PlaceId,
		revision = 0,
		snapshot = {},
		max_batch_ops = 2000,
		capabilities = { "animation", "images" },
	})
	if status ~= 200 or type(res) ~= "table" then
		local msg = if type(res) == "table" and res.error then res.error else tostring(res)
		log(("No se pudo emparejar (%s): %s"):format(tostring(status), msg))
		if status == 0 then
			log("¿Está Creativity abierto? ¿Permitiste las solicitudes HTTP del plugin a 127.0.0.1?")
		end
		return
	end
	state.token = res.token
	state.projectId = res.project_id
	state.projectName = res.project_name
	state.pollMs = res.poll_interval_ms or 300
	state.proto = Protocol.new(env, Schema, res.project_id)
	state.animation = Animation.new(env, Protocol, res.project_id)
	state.proto:scan(containers)
	codeBox.Text = ""
	setStatus("emparejado")
	log("Emparejado con «" .. res.project_name .. "»")
	if #state.proto.duplicates > 0 then
		log(("Aviso: %d instancias duplicadas comparten ID; se ignoran las copias"):format(#state.proto.duplicates))
	end
	-- Send the managed state so Creativity can rebase (no duplicates on reconnect).
	sendReport("conexión")
	loopId += 1
	task.spawn(pollLoop, loopId)
end

connectBtn.MouseButton1Click:Connect(connect)
disconnectBtn.MouseButton1Click:Connect(function()
	disconnect(true)
	log("Desconectado")
end)
linkBtn.MouseButton1Click:Connect(function()
	reportMeshes(Selection:Get(), "Selección")
end)
rigBtn.MouseButton1Click:Connect(sendRig)
plugin.Unloading:Connect(function()
	disconnect(true)
end)

setStatus("desconectado")
