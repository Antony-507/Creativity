-- Minimal stand-ins for the Roblox types and Instance API the Protocol
-- module uses. Enough to exercise validation, application, compensation
-- and snapshots outside Studio; not a Roblox emulator.

local Color3 = { new = function(r, g, b) return { R = r, G = g, B = b } end }
local UDim = { new = function(s, o) return { Scale = s, Offset = o } end }
local UDim2 = { new = function(xs, xo, ys, yo) return { X = UDim.new(xs, xo), Y = UDim.new(ys, yo) } end }
local Vector2 = { new = function(x, y) return { X = x, Y = y } end }
local Rect = { new = function(a, b, c, d) return { Min = Vector2.new(a, b), Max = Vector2.new(c, d) } end }

local Vector3 = { new = function(x, y, z) return { X = x, Y = y, Z = z } end }
-- Stored as a matrix, like Roblox.
local CFrame = {
	new = function(x, y, z, qx, qy, qz, qw)
		local c = {
			x, y, z,
			1 - 2 * (qy * qy + qz * qz), 2 * (qx * qy - qz * qw), 2 * (qx * qz + qy * qw),
			2 * (qx * qy + qz * qw), 1 - 2 * (qx * qx + qz * qz), 2 * (qy * qz - qx * qw),
			2 * (qx * qz - qy * qw), 2 * (qy * qz + qx * qw), 1 - 2 * (qx * qx + qy * qy),
		}
		return { GetComponents = function() return table.unpack(c) end }
	end,
}

local KNOWN_ENUMS = {
	CollisionFidelity = { "Default", "Hull", "Box", "PreciseConvexDecomposition" },
	RenderFidelity = { "Automatic", "Precise", "Performance" },
	Material = { "Plastic", "Metal", "Neon" },
	AnimationPriority = { "Core", "Idle", "Movement", "Action", "Action2", "Action3", "Action4" },
	PoseEasingStyle = { "Linear", "Constant" },
	PartType = { "Block", "Ball", "Cylinder", "Wedge" },
	AlphaMode = { "Overlay", "Transparency" },
	Font = { "Gotham", "GothamBold", "GothamBlack", "SourceSans" },
	ZIndexBehavior = { "Global", "Sibling" },
	TextXAlignment = { "Left", "Center", "Right" },
	TextYAlignment = { "Top", "Center", "Bottom" },
	ScaleType = { "Stretch", "Fit", "Crop" },
	ApplyStrokeMode = { "Contextual", "Border" },
}
local Enum = setmetatable({}, {
	__index = function(_, enumName)
		local items = KNOWN_ENUMS[enumName]
		if not items then error("not a valid EnumType: " .. tostring(enumName)) end
		return setmetatable({}, {
			__index = function(_, itemName)
				for _, n in items do
					if n == itemName then return { Name = n, EnumType = enumName } end
				end
				error(itemName .. " is not a valid EnumItem")
			end,
		})
	end,
})

local DEFAULTS = {
	Text = "Label", TextSize = 14, Visible = true, BackgroundTransparency = 0,
	Size = UDim2.new(0, 100, 0, 100), Position = UDim2.new(0, 0, 0, 0),
}

local Instance = {}
local registered = {}
local function register(seq)
	table.insert(registered, seq)
	registered["temp://" .. #registered] = seq
	return "temp://" .. #registered
end
local newInstance
newInstance = function(class)
	local data = { ClassName = class, Name = class, Parent = nil, _children = {}, _attrs = {}, _props = {} }
	local inst
	local methods = {}
	function methods:IsA(c) return c == class or (c == "BasePart" and (class == "Part" or class == "MeshPart")) end
	function methods:GetAttribute(k) return data._attrs[k] end
	function methods:SetAttribute(k, v) data._attrs[k] = v end
	function methods:GetChildren()
		local out = {}
		for _, c in data._children do table.insert(out, c) end
		return out
	end
	function methods:GetDescendants()
		local out = {}
		local function walk(n)
			for _, c in n:GetChildren() do
				table.insert(out, c)
				walk(c)
			end
		end
		walk(inst)
		return out
	end
	function methods:IsDescendantOf(other)
		local p = data.Parent
		while p do
			if p == other then return true end
			p = p.Parent
		end
		return false
	end
	-- Deep, and references inside the copy point inside the copy.
	function methods:_copy(map)
		local c = newInstance(class)
		map[inst] = c
		c.Name = data.Name
		for k, v in data._props do c:_force(k, v) end
		for k, v in data._attrs do c:SetAttribute(k, v) end
		for _, x in data._children do x:_copy(map).Parent = c end
		return c
	end
	function methods:Clone()
		local map = {}
		local c = inst:_copy(map)
		for _, x in map do
			for _, k in { "Part0", "Part1", "Attachment0", "Attachment1" } do
				if map[x[k]] then x:_force(k, map[x[k]]) end
			end
		end
		return c
	end
	-- An Animator that holds the last keyframe before each instant.
	if class == "Animator" then
		function methods:LoadAnimation(anim)
			local seq = registered[anim.AnimationId]
			local frames = seq:GetChildren()
			local track = { Length = frames[#frames].Time, Looped = seq.Loop, Priority = seq.Priority, TimePosition = 0, speed = 0, signals = {} }
			function track:Play(_, _, speed) track.speed = speed end
			function track:AdjustSpeed(s) track.speed = s end
			function track:GetMarkerReachedSignal(name)
				return { Connect = function(_, f)
					track.signals[name] = f
					return { Disconnect = function() track.signals[name] = nil end }
				end }
			end
			data._track = track
			data._frames = frames
			return track
		end
		function methods:StepAnimations(dt)
			local track = data._track
			local from = track.TimePosition
			track.TimePosition += dt * track.speed
			local poses = {}
			local function walk(p)
				if p.ClassName == "Pose" and p.Weight == 1 then poses[p.Name] = p.CFrame end
				for _, c in p:GetChildren() do walk(c) end
			end
			for _, f in data._frames do
				if f.Time <= track.TimePosition + 1e-6 then walk(f) end
				for _, m in f:GetChildren() do
					if m.ClassName == "KeyframeMarker" and f.Time > from and f.Time <= track.TimePosition and track.signals[m.Name] then
						track.signals[m.Name]()
					end
				end
			end
			for _, j in data.Parent.Parent:GetDescendants() do
				if j.ClassName == "Motor6D" and poses[j.Part1.Name] then j.Transform = poses[j.Part1.Name] end
				if j.ClassName == "Bone" and poses[j.Name] then j.Transform = poses[j.Name] end
			end
		end
	end
	function methods:_force(k, v) data._props[k] = v end
	function methods:ApplyMesh(other)
		for _, k in { "MeshId", "CollisionFidelity", "RenderFidelity" } do data._props[k] = other[k] end
		-- Roblox resizes to the new mesh.
		data._props.Size = other.Size
	end
	function methods:Destroy()
		inst.Parent = nil
		data._destroyed = true
	end
	inst = setmetatable({}, {
		__index = function(_, k)
			if methods[k] then return methods[k] end
			if k == "ClassName" or k == "Name" or k == "Parent" then return data[k] end
			local v = data._props[k]
			if v == nil then v = DEFAULTS[k] end
			return v
		end,
		__newindex = function(_, k, v)
			if data._destroyed then error("instance destroyed") end
			if k == "Parent" then
				local old = data.Parent
				if old then old:_removeChild(inst) end
				data.Parent = v
				if v then v:_addChild(inst) end
			elseif k == "Name" then
				data.Name = v
			elseif class == "MeshPart" and (k == "MeshId" or k == "CollisionFidelity" or k == "RenderFidelity") then
				error(k .. " cannot be written")
			elseif k == "Text" and v == "boom" then
				error("simulated property failure")
			else
				data._props[k] = v
			end
		end,
	})
	function methods:_addChild(c) table.insert(data._children, c) end
	function methods:_removeChild(c)
		for i, x in data._children do
			if x == c then table.remove(data._children, i) return end
		end
	end
	return inst
end
Instance.new = newInstance

local loaded = {}
local function createMesh(id, collision, render)
	if id == "rbxassetid://404" then error("asset not found") end
	table.insert(loaded, id)
	local m = newInstance("MeshPart")
	m:_force("MeshId", id)
	m:_force("CollisionFidelity", collision)
	m:_force("RenderFidelity", render)
	m:_force("Size", Vector3.new(1, 1, 1))
	return m
end

return { registered = registered, register = register, wait = function() return 0.1 end, place = function() end, Vector3 = Vector3, CFrame = CFrame, createMesh = createMesh, loaded = loaded, Color3 = Color3, UDim = UDim, UDim2 = UDim2, Vector2 = Vector2, Rect = Rect, Enum = Enum, Instance = Instance }
