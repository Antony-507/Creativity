--!strict
-- Creativity Bridge: rigs, preview poses, comparison and editable sequences.
-- Pure logic like Protocol: Roblox comes in through `env`, and what arrives
-- is data that gets validated, never code.
--
--   * previews and comparisons run on a clone, never on the rig itself;
--   * a rig that is not the one the clip was made for is refused;
--   * installing creates the editable sequence. Publishing is not done here.

local Animation = {}
Animation.__index = Animation

local ATTR_CLIP = "CreativityClip"
local ATTR_PROJECT = "CreativityProject"
local ATTR_REVISION = "CreativityRevision"
local ATTR_FINGERPRINT = "CreativityFingerprint"
local FOLDER = "CreativityAnimations"
local TOLERANCE = 0.01
local MAX_FRAMES = 20000
local IDENTITY = { x = 0, y = 0, z = 0, qx = 0, qy = 0, qz = 0, qw = 1 }

function Animation.new(env: any, protocol: any, projectId: string)
	local self = setmetatable({}, Animation)
	self.env = env
	self.protocol = protocol
	self.projectId = projectId
	self.model = nil -- last rig used
	self.clone = nil
	self.cloneOf = nil
	return self
end

local function isFinite(n: any): boolean
	return type(n) == "number" and n == n and n ~= math.huge and n ~= -math.huge
end

local function find(parent: any, test: (any) -> boolean): any
	for _, c in parent:GetChildren() do
		if test(c) then
			return c
		end
	end
	return nil
end

-- Joints an Animator drives. Upgraded avatars use AnimationConstraint, and
-- skinned meshes have bones, which turn at their place in what they hang from.
local function readJoint(inst: any): any
	if inst.ClassName == "Motor6D" then
		if inst.Part0 and inst.Part1 then
			return { inst = inst, name = inst.Name, part0 = inst.Part0, part1 = inst.Part1, c0 = inst.C0, c1 = inst.C1 }
		end
	elseif inst.ClassName == "AnimationConstraint" then
		local a, b = inst.Attachment0, inst.Attachment1
		if a and b and a.Parent and b.Parent then
			return { inst = inst, name = inst.Name, part0 = a.Parent, part1 = b.Parent, c0 = a.CFrame, c1 = b.CFrame }
		end
	elseif inst.ClassName == "Bone" then
		local up = inst.Parent
		if up and (up.ClassName == "Bone" or up:IsA("BasePart")) then
			return { inst = inst, name = inst.Name, part0 = up, part1 = inst, c0 = inst.CFrame, bone = true }
		end
	end
	return nil
end

-- Bones of hair and clothes are not the rig's.
local function worn(inst: any): boolean
	while inst and inst.ClassName ~= "Model" do
		if inst.ClassName == "Accessory" then
			return true
		end
		inst = inst.Parent
	end
	return false
end

local function jointsOf(model: any): { any }
	local out = {}
	for _, d in model:GetDescendants() do
		local j = readJoint(d)
		if j and j.part0:IsDescendantOf(model) and j.part1:IsDescendantOf(model) and not (j.bone and worn(d)) then
			table.insert(out, j)
		end
	end
	return out
end

local function modelOf(inst: any): any
	while inst and inst.ClassName ~= "Model" do
		inst = inst.Parent
	end
	return inst
end

function Animation:wire(cf: any): any
	return self.protocol.encode(self.protocol, "cframe", cf).value
end

---------------------------------------------------------------------------
-- Rigs
---------------------------------------------------------------------------

-- The selected rig as data, or nil and why not.
function Animation:collectRig(selection: { any }): (any, string?)
	local model
	for _, inst in selection do
		model = modelOf(inst)
		if model then
			break
		end
	end
	if not model then
		return nil, "Selecciona el modelo de un rig"
	end
	local joints = jointsOf(model)
	if #joints == 0 then
		return nil, model.Name .. " no tiene Motor6D, AnimationConstraint ni huesos"
	end
	local parts, seen, report = {}, {}, {}
	for _, j in joints do
		for _, p in { j.part0, j.part1 } do
			if not seen[p] and p.ClassName ~= "Bone" then
				seen[p] = true
				local size, color = p.Size, p.Color
				local shape = nil
				if p.ClassName == "Part" and p.Shape then
					shape = p.Shape.Name
				end
				table.insert(parts, {
					name = p.Name,
					size = { x = size.X, y = size.Y, z = size.Z },
					cframe = self:wire(p.CFrame),
					color = { r = color.R, g = color.G, b = color.B },
					transparency = p.Transparency,
					shape = shape,
					mesh = p.ClassName == "MeshPart",
				})
			end
		end
		table.insert(report, { name = j.name, part0 = j.part0.Name, part1 = j.part1.Name, c0 = self:wire(j.c0), c1 = if j.bone then IDENTITY else self:wire(j.c1), bone = j.bone == true })
	end
	self.model = model
	return { model = model.Name, parts = parts, joints = report }, nil
end

local function differs(a: any, b: any): boolean
	local x, y = { a:GetComponents() }, { b:GetComponents() }
	for i = 1, 12 do
		if math.abs(x[i] - y[i]) > TOLERANCE then
			return true
		end
	end
	return false
end

-- Why a model is not the rig of a clip, or its joints by part name.
function Animation:match(model: any, spec: any): (any, string?)
	local have, count = {}, 0
	local bones = false
	for _, want in spec.joints do
		bones = bones or want.bone == true
	end
	for _, j in jointsOf(model) do
		-- A clip of parts alone does not mind the bones.
		if j.bone and not bones then
			continue
		end
		if have[j.part1.Name] then
			return nil, ("%s tiene dos uniones hacia «%s»"):format(model.Name, j.part1.Name)
		end
		have[j.part1.Name] = j
		count += 1
	end
	for _, want in spec.joints do
		local j = have[want.part1]
		if not j or j.part0.Name ~= want.part0 or (j.bone == true) ~= (want.bone == true) then
			return nil, ("el rig no coincide: falta la unión %s → %s"):format(tostring(want.part0), tostring(want.part1))
		end
		local ok0, c0 = self.protocol.readCFrame(self.env, want.c0)
		local ok1, c1 = self.protocol.readCFrame(self.env, want.c1)
		if not ok0 or not ok1 then
			return nil, "uniones inválidas"
		end
		if differs(c0, j.c0) or (not j.bone and differs(c1, j.c1)) then
			return nil, ("el rig no coincide: la unión de «%s» tiene otra pose base"):format(want.part1)
		end
	end
	if count ~= #spec.joints then
		return nil, ("el rig no coincide: tiene %d uniones y el clip espera %d"):format(count, #spec.joints)
	end
	return have, nil
end

-- The selected rig, or the last one used, if it is the one of the clip.
function Animation:findRig(spec: any, selection: { any }): (any, string?)
	local why = nil
	local tried = {}
	local function try(model: any): boolean
		if not model or tried[model] or model == self.clone then
			return false
		end
		tried[model] = true
		local have, err = self:match(model, spec)
		why = why or err
		return have ~= nil
	end
	for _, inst in selection do
		local m = modelOf(inst)
		if try(m) then
			return m, nil
		end
	end
	if self.model and self.model.Parent and try(self.model) then
		return self.model, nil
	end
	return nil, why or ("selecciona en Studio el rig «%s»"):format(tostring(spec.model))
end

---------------------------------------------------------------------------
-- Clone
---------------------------------------------------------------------------
function Animation:clear()
	if self.clone then
		self.clone:Destroy()
		self.clone = nil
		self.cloneOf = nil
	end
end

function Animation:makeClone(model: any, spec: any): any
	self:clear()
	local clone = model:Clone()
	clone.Name = model.Name .. " (Creativity)"
	clone.Archivable = false
	for _, d in clone:GetDescendants() do
		if d.ClassName == "Script" or d.ClassName == "LocalScript" or d.ClassName == "ModuleScript" then
			d:Destroy()
		end
	end
	-- Only the root is held: the joints place the rest.
	for _, j in jointsOf(clone) do
		if not j.bone then
			j.part1.Anchored = false
		end
	end
	for _, j in jointsOf(clone) do
		if j.part0.Name == spec.root then
			j.part0.Anchored = true
		end
	end
	self.env.place(clone, model)
	clone.Parent = self.env.workspace
	self.clone = clone
	self.cloneOf = model
	return clone
end

---------------------------------------------------------------------------
-- Sequences
---------------------------------------------------------------------------

-- A KeyframeSequence from data. Errors on anything malformed.
function Animation:build(spec: any, seq: any): any
	local env = self.env
	assert(type(seq.name) == "string" and type(seq.frames) == "table", "secuencia inválida")
	assert(#seq.frames > 0 and #seq.frames <= MAX_FRAMES, "demasiados fotogramas clave")
	assert(type(seq.priority) == "string" and string.match(seq.priority, "^%w+$"), "prioridad inválida")
	local children = {}
	for _, j in spec.joints do
		children[j.part0] = children[j.part0] or {}
		table.insert(children[j.part0], j.part1)
	end
	local out = env.Instance.new("KeyframeSequence")
	out.Name = seq.name
	out.Loop = seq.looped == true
	out.Priority = env.Enum.AnimationPriority[seq.priority]
	for _, f in seq.frames do
		assert(isFinite(f.time) and f.time >= 0, "instante inválido")
		local poses = {}
		for _, p in f.poses do
			assert(type(p.part) == "string", "pose inválida")
			local ok, cf = self.protocol.readCFrame(env, p.cframe)
			assert(ok, "pose inválida de " .. p.part)
			poses[p.part] = { cf = cf, constant = p.constant == true }
		end
		local key = env.Instance.new("Keyframe")
		key.Time = f.time
		local function add(part: string, parent: any, depth: number)
			assert(depth < 200, "el rig forma un ciclo")
			local pose = env.Instance.new("Pose")
			pose.Name = part
			local v = poses[part]
			if v then
				pose.CFrame = v.cf
				pose.Weight = 1
				pose.EasingStyle = if v.constant then env.Enum.PoseEasingStyle.Constant else env.Enum.PoseEasingStyle.Linear
			else
				-- Only holds its place in the hierarchy.
				pose.Weight = 0
			end
			pose.Parent = parent
			for _, c in children[part] or {} do
				add(c, pose, depth + 1)
			end
		end
		add(spec.root, key, 0)
		for _, m in f.markers or {} do
			local mark = env.Instance.new("KeyframeMarker")
			mark.Name = tostring(m.name)
			mark.Value = tostring(m.value)
			mark.Parent = key
		end
		key.Parent = out
	end
	return out
end

function Animation:pose(model: any, job: any): any
	local clone = self.clone
	if not clone or not clone.Parent or self.cloneOf ~= model then
		clone = self:makeClone(model, job.rig)
	end
	local have, err = self:match(clone, job.rig)
	assert(have, err)
	for part, j in have do
		local x = job.transforms[part]
		if x then
			local ok, cf = self.protocol.readCFrame(self.env, x)
			assert(ok, "pose inválida de " .. part)
			j.inst.Transform = cf
		else
			j.inst.Transform = self.env.CFrame.new(0, 0, 0, 0, 0, 0, 1)
		end
	end
	return { ok = true }
end

-- Evaluate with Studio's own Animator and measure the joints.
function Animation:compare(model: any, job: any): any
	local env = self.env
	local seq = self:build(job.rig, job.sequence)
	local clone = self:makeClone(model, job.rig)
	local owner = find(clone, function(c)
		return c.ClassName == "Humanoid" or c.ClassName == "AnimationController"
	end)
	if not owner then
		owner = env.Instance.new("AnimationController")
		owner.Parent = clone
	end
	local animator = find(owner, function(c)
		return c.ClassName == "Animator"
	end)
	if not animator then
		animator = env.Instance.new("Animator")
		animator.Parent = owner
	end
	local have, err = self:match(clone, job.rig)
	assert(have, err)
	local anim = env.Instance.new("Animation")
	-- A temporary id of this Studio session, not a published asset.
	anim.AnimationId = env.register(seq)
	local track = animator:LoadAnimation(anim)
	local waited = 0
	while track.Length <= 0 and waited < 5 do
		waited += env.wait()
	end
	assert(track.Length > 0, "Studio no cargó la animación temporal")

	local samples = {}
	track:Play(0, 1, 0)
	for _, t in job.times do
		assert(isFinite(t), "instante inválido")
		track.TimePosition = t
		animator:StepAnimations(1 / 60)
		local transforms = {}
		for part, j in have do
			transforms[part] = self:wire(j.inst.Transform)
		end
		table.insert(samples, { time = t, transforms = transforms })
	end

	local markers, names, links = {}, {}, {}
	for _, f in job.sequence.frames do
		for _, m in f.markers or {} do
			if not names[m.name] then
				names[m.name] = true
				table.insert(links, track:GetMarkerReachedSignal(m.name):Connect(function()
					table.insert(markers, m.name)
				end))
			end
		end
	end
	track.TimePosition = 0
	track:AdjustSpeed(1)
	for _ = 1, math.min(MAX_FRAMES, math.ceil(track.Length * 60) - 1) do
		animator:StepAnimations(1 / 60)
	end
	env.wait()
	env.wait()
	for _, l in links do
		l:Disconnect()
	end
	return {
		ok = true,
		samples = samples,
		length = track.Length,
		looped = track.Looped,
		priority = track.Priority.Name,
		markers = markers,
	}
end

-- A folder and, in it, the instance of a clip. Only instances with this
-- project's attributes are ever replaced.
function Animation:folder(parent: any): any
	local f = find(parent, function(c)
		return c.ClassName == "Folder" and c.Name == FOLDER
	end)
	if not f then
		f = self.env.Instance.new("Folder")
		f.Name = FOLDER
		f.Parent = parent
	end
	return f
end

function Animation:managed(folder: any, class: string, clip: string): any
	return find(folder, function(c)
		return c.ClassName == class and c:GetAttribute(ATTR_CLIP) == clip and c:GetAttribute(ATTR_PROJECT) == self.projectId
	end)
end

function Animation:mark(inst: any, job: any)
	inst:SetAttribute(ATTR_PROJECT, self.projectId)
	inst:SetAttribute(ATTR_CLIP, job.sequence.clip)
	inst:SetAttribute(ATTR_REVISION, job.sequence.revision)
	inst:SetAttribute(ATTR_FINGERPRINT, job.rig.fingerprint)
end

function Animation:install(job: any): any
	local env = self.env
	local seq = self:build(job.rig, job.sequence)
	self:mark(seq, job)
	local folder = self:folder(env.serverStorage)
	local old = self:managed(folder, "KeyframeSequence", job.sequence.clip)
	seq.Parent = folder
	if old then
		old:Destroy()
	end
	local message = "ServerStorage." .. FOLDER .. "." .. seq.Name
	local id = job.sequence.published
	if id then
		assert(isFinite(id) and id > 0 and id % 1 == 0, "AnimationId inválido")
		local links = self:folder(env.replicatedStorage)
		local link = self:managed(links, "Animation", job.sequence.clip)
		if not link then
			link = env.Instance.new("Animation")
			link.Parent = links
		end
		link.Name = seq.Name
		link.AnimationId = ("rbxassetid://%.0f"):format(id)
		self:mark(link, job)
		message ..= " y su enlace en ReplicatedStorage." .. FOLDER
	end
	return { ok = true, message = message }
end

-- Run a job. Never errors: the result says what happened.
function Animation:run(job: any, selection: { any }): any
	local ok, result = pcall(function()
		if job.op == "clear" then
			self:clear()
			return { ok = true }
		end
		if type(job.rig) ~= "table" or type(job.rig.joints) ~= "table" or type(job.rig.root) ~= "string" then
			return { ok = false, message = "rig inválido" }
		end
		local model, why = self:findRig(job.rig, selection)
		if not model then
			return { ok = false, message = why }
		end
		self.model = model
		if job.op == "pose" then
			return self:pose(model, job)
		elseif job.op == "compare" then
			local done, r = pcall(function()
				return self:compare(model, job)
			end)
			-- Whatever happened, the clone goes.
			self:clear()
			assert(done, r)
			return r
		elseif job.op == "install" then
			return self:install(job)
		end
		return { ok = false, message = "operación desconocida" }
	end)
	if not ok then
		result = { ok = false, message = tostring(result) }
	end
	result.id = job.id
	return result
end

return Animation
