--!strict
-- Creativity Bridge: value decoding, validation and batch application.
-- Pure logic: Roblox globals are injected through `env`, so this module is
-- unit-tested outside Studio (see crates in apps/cli tests).
--
-- Rules (plan §12.4):
--   * only allowlisted classes/properties (Schema), typed values;
--   * nothing received is ever turned into executable code;
--   * validate the whole batch before mutating anything;
--   * on a partial failure, compensate in reverse order.

local Protocol = {}
Protocol.__index = Protocol

local ATTR_PROJECT = "CreativityProject"
local ATTR_NODE = "CreativityNode"
local ATTR_PROPS = "CreativityProps"
local ATTR_REVISION = "CreativityRevision"
Protocol.ATTR_PROJECT = ATTR_PROJECT
Protocol.ATTR_NODE = ATTR_NODE
Protocol.ATTR_REVISION = ATTR_REVISION

function Protocol.new(env: any, schema: any, projectId: string)
	local self = setmetatable({}, Protocol)
	self.env = env
	self.schema = schema
	self.projectId = projectId
	self.registry = {} -- nodeId -> Instance
	self.duplicates = {}
	self.containers = {} -- service name -> Instance
	self.templates = {} -- mesh key -> MeshPart
	return self
end

-- Properties of a MeshPart that only exist on a mesh made by AssetService.
local MESH_PROPS = { MeshId = true, CollisionFidelity = true, RenderFidelity = true }

local function isFiniteNumber(n: any): boolean
	return type(n) == "number" and n == n and n ~= math.huge and n ~= -math.huge
end

local function propSpec(schema, class: string, prop: string)
	local c = schema.classes[class]
	if not c then
		return nil, "clase no permitida: " .. tostring(class)
	end
	local p = c.props[prop]
	if not p then
		return nil, class .. "." .. tostring(prop) .. " no está en la lista permitida"
	end
	return p, nil
end

function Protocol.readCFrame(env: any, x: any): (boolean, any)
	if type(x) ~= "table" then return false, "CFrame inválido" end
	for _, c in { "x", "y", "z", "qx", "qy", "qz", "qw" } do
		if not isFiniteNumber(x[c]) then return false, "CFrame inválido" end
	end
	if x.qx * x.qx + x.qy * x.qy + x.qz * x.qz + x.qw * x.qw < 0.5 then
		return false, "CFrame sin rotación válida"
	end
	return true, env.CFrame.new(x.x, x.y, x.z, x.qx, x.qy, x.qz, x.qw)
end

-- Decode a wire value `{ type = ..., value = ... }` into a Roblox value.
function Protocol:decode(class: string, prop: string, v: any): (boolean, any)
	local spec, err = propSpec(self.schema, class, prop)
	if not spec then
		return false, err
	end
	if type(v) ~= "table" or v.type ~= spec.kind then
		return false, class .. "." .. prop .. " espera " .. spec.kind
	end
	local env, x = self.env, v.value
	local k = spec.kind
	if k == "string" then
		if type(x) ~= "string" then return false, "texto inválido" end
		return true, x
	elseif k == "number" then
		if not isFiniteNumber(x) then return false, "número inválido" end
		return true, x
	elseif k == "bool" then
		if type(x) ~= "boolean" then return false, "booleano inválido" end
		return true, x
	elseif k == "content" then
		if type(x) ~= "string" then return false, "contenido inválido" end
		if x ~= "" and string.sub(x, 1, 13) ~= "rbxassetid://" and string.sub(x, 1, 11) ~= "rbxasset://" then
			return false, "el contenido debe ser rbxassetid://"
		end
		return true, x
	elseif k == "color3" then
		if type(x) ~= "table" or not (isFiniteNumber(x.r) and isFiniteNumber(x.g) and isFiniteNumber(x.b)) then
			return false, "Color3 inválido"
		end
		return true, env.Color3.new(x.r, x.g, x.b)
	elseif k == "udim" then
		if type(x) ~= "table" or not (isFiniteNumber(x.scale) and isFiniteNumber(x.offset)) then
			return false, "UDim inválido"
		end
		return true, env.UDim.new(x.scale, x.offset)
	elseif k == "udim2" then
		if type(x) ~= "table" or type(x.x) ~= "table" or type(x.y) ~= "table" then
			return false, "UDim2 inválido"
		end
		local a, b = x.x, x.y
		if not (isFiniteNumber(a.scale) and isFiniteNumber(a.offset) and isFiniteNumber(b.scale) and isFiniteNumber(b.offset)) then
			return false, "UDim2 inválido"
		end
		return true, env.UDim2.new(a.scale, a.offset, b.scale, b.offset)
	elseif k == "vector2" then
		if type(x) ~= "table" or not (isFiniteNumber(x.x) and isFiniteNumber(x.y)) then
			return false, "Vector2 inválido"
		end
		return true, env.Vector2.new(x.x, x.y)
	elseif k == "rect" then
		if type(x) ~= "table" or type(x.min) ~= "table" or type(x.max) ~= "table" then
			return false, "Rect inválido"
		end
		local a, b = x.min, x.max
		if not (isFiniteNumber(a.x) and isFiniteNumber(a.y) and isFiniteNumber(b.x) and isFiniteNumber(b.y)) then
			return false, "Rect inválido"
		end
		return true, env.Rect.new(a.x, a.y, b.x, b.y)
	elseif k == "enum" then
		if type(x) ~= "table" or x.enum ~= spec.enum or type(x.item) ~= "string" then
			return false, "se esperaba Enum." .. tostring(spec.enum)
		end
		if not string.match(x.item, "^%w+$") then
			return false, "nombre de Enum inválido"
		end
		local ok, item = pcall(function()
			return env.Enum[spec.enum][x.item]
		end)
		if not ok or item == nil then
			return false, "Enum." .. spec.enum .. "." .. x.item .. " no existe"
		end
		return true, item
	elseif k == "vector3" then
		if type(x) ~= "table" or not (isFiniteNumber(x.x) and isFiniteNumber(x.y) and isFiniteNumber(x.z)) then
			return false, "Vector3 inválido"
		end
		return true, env.Vector3.new(x.x, x.y, x.z)
	elseif k == "cframe" then
		return Protocol.readCFrame(env, x)
	elseif k == "ref" then
		if type(x) ~= "string" then return false, "referencia inválida" end
		-- nil while validating a batch that still has to create the target.
		return true, self.registry[x]
	end
	return false, "tipo desconocido: " .. tostring(k)
end

-- Rotation matrix to a unit quaternion (Shepperd's method).
local function quaternion(cf: any): (number, number, number, number)
	local _, _, _, a, b, c, d, e, f, g, h, i = cf:GetComponents()
	local t = a + e + i
	if t > 0 then
		local s = math.sqrt(t + 1) * 2
		return (h - f) / s, (c - g) / s, (d - b) / s, s / 4
	elseif a > e and a > i then
		local s = math.sqrt(1 + a - e - i) * 2
		return s / 4, (b + d) / s, (c + g) / s, (h - f) / s
	elseif e > i then
		local s = math.sqrt(1 + e - a - i) * 2
		return (b + d) / s, s / 4, (f + h) / s, (c - g) / s
	end
	local s = math.sqrt(1 + i - a - e) * 2
	return (c + g) / s, (f + h) / s, s / 4, (d - b) / s
end

-- Encode a Roblox value back to the wire format (for snapshots).
function Protocol:encode(kind: string, value: any): any
	if kind == "vector3" then
		return { type = kind, value = { x = value.X, y = value.Y, z = value.Z } }
	elseif kind == "cframe" then
		local qx, qy, qz, qw = quaternion(value)
		local x, y, z = value:GetComponents()
		return { type = kind, value = { x = x, y = y, z = z, qx = qx, qy = qy, qz = qz, qw = qw } }
	elseif kind == "ref" then
		local id = value and value:GetAttribute(ATTR_PROJECT) == self.projectId and value:GetAttribute(ATTR_NODE)
		if type(id) ~= "string" or self.registry[id] ~= value then return nil end
		return { type = kind, value = id }
	elseif kind == "color3" then
		return { type = kind, value = { r = value.R, g = value.G, b = value.B } }
	elseif kind == "udim" then
		return { type = kind, value = { scale = value.Scale, offset = value.Offset } }
	elseif kind == "udim2" then
		return { type = kind, value = {
			x = { scale = value.X.Scale, offset = value.X.Offset },
			y = { scale = value.Y.Scale, offset = value.Y.Offset },
		} }
	elseif kind == "vector2" then
		return { type = kind, value = { x = value.X, y = value.Y } }
	elseif kind == "rect" then
		return { type = kind, value = {
			min = { x = value.Min.X, y = value.Min.Y },
			max = { x = value.Max.X, y = value.Max.Y },
		} }
	elseif kind == "enum" then
		return { type = kind, value = { enum = tostring(value.EnumType), item = value.Name } }
	end
	return { type = kind, value = value }
end

local function splitProps(s: any): { string }
	local out = {}
	if type(s) == "string" then
		for name in string.gmatch(s, "[^,]+") do
			table.insert(out, name)
		end
	end
	return out
end

local function joinProps(list: { string }): string
	table.sort(list)
	return table.concat(list, ",")
end

local function addProp(inst: any, prop: string)
	local list = splitProps(inst:GetAttribute(ATTR_PROPS))
	for _, p in list do
		if p == prop then return end
	end
	table.insert(list, prop)
	inst:SetAttribute(ATTR_PROPS, joinProps(list))
end

local function removeProp(inst: any, prop: string)
	local list, out = splitProps(inst:GetAttribute(ATTR_PROPS)), {}
	for _, p in list do
		if p ~= prop then table.insert(out, p) end
	end
	inst:SetAttribute(ATTR_PROPS, joinProps(out))
end

-- Rebuild the nodeId -> Instance registry from the managed containers
-- ({ StarterGui = ..., Workspace = ... }).
-- Instances sharing a node id (e.g. duplicated with Ctrl+D) are reported;
-- only the first keeps the identity.
function Protocol:scan(containers: any)
	self.containers = containers
	self.registry = {}
	self.duplicates = {}
	for _, container in containers do
		for _, inst in container:GetDescendants() do
			if inst:GetAttribute(ATTR_PROJECT) == self.projectId then
				local id = inst:GetAttribute(ATTR_NODE)
				if type(id) == "string" then
					if self.registry[id] then
						table.insert(self.duplicates, id)
					else
						self.registry[id] = inst
					end
				end
			end
		end
	end
end

function Protocol:isManaged(inst: any): boolean
	for _, container in self.containers do
		if inst:IsDescendantOf(container) then return true end
	end
	return false
end

-- Where instances of a class go when they have no managed parent.
function Protocol:home(class: string): any
	return self.containers[self.schema.classes[class].service]
end

local function meshKey(id: string, collision: string, render: string): string
	return id .. "|" .. collision .. "|" .. render
end

-- Mesh settings a batch leaves each MeshPart with: nodeId -> { id, collision, render }.
function Protocol:meshes(batch: any): { [string]: any }
	local out = {}
	local function put(t, prop, v)
		if prop == "MeshId" then
			t.id = v.value
		elseif prop == "CollisionFidelity" then
			t.collision = v.value.item
		elseif prop == "RenderFidelity" then
			t.render = v.value.item
		end
	end
	for _, op in batch.operations do
		if op.op == "create" and op.class == "MeshPart" then
			local t = { collision = "Default", render = "Automatic" }
			for prop, v in op.properties or {} do put(t, prop, v) end
			out[op.node_id] = t
		elseif op.op == "set_property" and MESH_PROPS[op.property] and op.value ~= nil then
			local inst = self.registry[op.node_id]
			local t = out[op.node_id]
			if not t and inst and inst.ClassName == "MeshPart" then
				t = { id = inst.MeshId, collision = inst.CollisionFidelity.Name, render = inst.RenderFidelity.Name }
			end
			if t then
				put(t, op.property, op.value)
				out[op.node_id] = t
			end
		end
	end
	return out
end

-- Load the meshes a validated batch needs. Yields, so it runs before the
-- undo recording and before anything changes. Returns the errors.
function Protocol:prepare(batch: any): { any }
	local errors = {}
	for node, m in self:meshes(batch) do
		if type(m.id) ~= "string" or m.id == "" then
			table.insert(errors, { index = 0, message = "MeshPart sin MeshId: " .. node })
			continue
		end
		local key = meshKey(m.id, m.collision, m.render)
		if not self.templates[key] then
			local ok, res = pcall(function()
				return self.env.createMesh(m.id, self.env.Enum.CollisionFidelity[m.collision], self.env.Enum.RenderFidelity[m.render])
			end)
			if ok and res then
				self.templates[key] = res
			else
				table.insert(errors, { index = 0, message = "no se pudo cargar la malla " .. m.id .. ": " .. tostring(res) })
			end
		end
	end
	return errors
end

function Protocol:revision(): number
	local best = 0
	for _, inst in self.registry do
		local r = inst:GetAttribute(ATTR_REVISION)
		if type(r) == "number" and r > best then best = r end
	end
	return best
end

function Protocol:snapshot(): { any }
	local out = {}
	for id, inst in self.registry do
		if self:isManaged(inst) then
			local parentId = nil
			local p = inst.Parent
			if p and p:GetAttribute(ATTR_PROJECT) == self.projectId then
				local pid = p:GetAttribute(ATTR_NODE)
				if self.registry[pid] == p then parentId = pid end
			end
			local props = {}
			local cls = self.schema.classes[inst.ClassName]
			if cls then
				for _, name in splitProps(inst:GetAttribute(ATTR_PROPS)) do
					local spec = cls.props[name]
					if spec then
						props[name] = self:encode(spec.kind, inst[name])
					end
				end
			end
			table.insert(out, { node_id = id, class = inst.ClassName, name = inst.Name, parent_id = parentId, properties = props })
		end
	end
	return out
end

-- Validate every operation against the current registry before mutating.
function Protocol:validate(batch: any): { any }
	local errors = {}
	local exists = {}
	local classOf = {}
	local refs = {}
	for id, inst in self.registry do
		if self:isManaged(inst) then
			exists[id] = true
			classOf[id] = inst.ClassName
		end
	end
	local function fail(i, msg)
		table.insert(errors, { index = i - 1, message = msg })
	end
	if batch.project_id ~= self.projectId then
		fail(1, "el lote pertenece a otro proyecto")
		return errors
	end
	for i, op in batch.operations do
		local kind = op.op
		if kind == "create" then
			local cls = self.schema.classes[op.class]
			if exists[op.node_id] then
				fail(i, "el nodo ya existe: " .. tostring(op.node_id))
			elseif not cls then
				fail(i, "clase no permitida: " .. tostring(op.class))
			elseif op.parent_id ~= nil and not exists[op.parent_id] then
				fail(i, "padre inexistente")
			elseif op.parent_id == nil and not cls.top_level then
				fail(i, op.class .. " no puede estar suelto")
			elseif op.parent_id ~= nil and self.schema.classes[classOf[op.parent_id]].service ~= cls.service then
				fail(i, op.class .. " no puede estar en " .. classOf[op.parent_id])
			elseif type(op.name) ~= "string" or #op.name == 0 or #op.name > 100 then
				fail(i, "nombre inválido")
			else
				for prop, v in (op.properties or {}) do
					local ok, err = self:decode(op.class, prop, v)
					if not ok then fail(i, err) end
					if ok and v.type == "ref" then table.insert(refs, { i, v.value }) end
				end
				exists[op.node_id] = true
				classOf[op.node_id] = op.class
			end
		elseif kind == "set_property" then
			if not exists[op.node_id] then
				fail(i, "nodo inexistente")
			elseif op.value ~= nil then
				local ok, err = self:decode(classOf[op.node_id], op.property, op.value)
				if not ok then fail(i, err) end
				if ok and op.value.type == "ref" then table.insert(refs, { i, op.value.value }) end
			else
				local _, err = propSpec(self.schema, classOf[op.node_id], op.property)
				if err then fail(i, err) end
			end
		elseif kind == "rename" then
			if not exists[op.node_id] then fail(i, "nodo inexistente")
			elseif type(op.name) ~= "string" or #op.name == 0 or #op.name > 100 then fail(i, "nombre inválido") end
		elseif kind == "reparent" then
			if not exists[op.node_id] then fail(i, "nodo inexistente")
			elseif op.parent_id ~= nil and not exists[op.parent_id] then fail(i, "padre inexistente") end
		elseif kind == "delete" then
			if not exists[op.node_id] then
				fail(i, "nodo inexistente")
			else
				exists[op.node_id] = nil
			end
		else
			fail(i, "operación desconocida: " .. tostring(kind))
		end
	end
	for _, r in refs do
		if not exists[r[2]] then fail(r[1], "la referencia apunta a un nodo que no existe") end
	end
	return errors
end

-- Apply a validated and prepared batch. Returns (ok, errors). On failure every applied
-- step is compensated in reverse order.
function Protocol:apply(batch: any): (boolean, { any })
	local env = self.env
	local undo = {}
	local registry = self.registry
	local projectId = self.projectId
	local meshes = self:meshes(batch)
	local meshDone = {}
	local function template(id: string): any
		local m = meshes[id]
		return self.templates[meshKey(m.id, m.collision, m.render)]
	end

	local function default(class: string, prop: string)
		local tmp = env.Instance.new(class)
		local v = tmp[prop]
		tmp:Destroy()
		return v
	end

	for i, op in batch.operations do
		local ok, err = pcall(function()
			local kind = op.op
			if kind == "create" then
				-- A clone of the prepared mesh: MeshId cannot be written.
				local inst = if op.class == "MeshPart" then template(op.node_id):Clone() else env.Instance.new(op.class)
				meshDone[op.node_id] = true
				inst.Name = op.name
				inst:SetAttribute(ATTR_PROJECT, projectId)
				inst:SetAttribute(ATTR_NODE, op.node_id)
				local names = {}
				for prop, v in (op.properties or {}) do
					if not (op.class == "MeshPart" and MESH_PROPS[prop]) then
						local _, value = self:decode(op.class, prop, v)
						inst[prop] = value
					end
					table.insert(names, prop)
				end
				inst:SetAttribute(ATTR_PROPS, joinProps(names))
				inst.Parent = if op.parent_id then registry[op.parent_id] else self:home(op.class)
				registry[op.node_id] = inst
				table.insert(undo, function()
					registry[op.node_id] = nil
					inst:Destroy()
				end)
			elseif kind == "set_property" then
				local inst = registry[op.node_id]
				local old = inst[op.property]
				local oldProps = inst:GetAttribute(ATTR_PROPS)
				if inst.ClassName == "MeshPart" and MESH_PROPS[op.property] and op.value ~= nil then
					-- One swap covers every mesh property the batch sets.
					if not meshDone[op.node_id] then
						meshDone[op.node_id] = true
						local before, size = inst:Clone(), inst.Size
						inst:ApplyMesh(template(op.node_id))
						inst.Size = size
						table.insert(undo, function()
							inst:ApplyMesh(before)
							inst.Size = size
						end)
					end
					addProp(inst, op.property)
					table.insert(undo, function() inst:SetAttribute(ATTR_PROPS, oldProps) end)
					return
				end
				if op.value ~= nil then
					local _, value = self:decode(inst.ClassName, op.property, op.value)
					inst[op.property] = value
					addProp(inst, op.property)
				else
					inst[op.property] = default(inst.ClassName, op.property)
					removeProp(inst, op.property)
				end
				table.insert(undo, function()
					inst[op.property] = old
					inst:SetAttribute(ATTR_PROPS, oldProps)
				end)
			elseif kind == "rename" then
				local inst = registry[op.node_id]
				local old = inst.Name
				inst.Name = op.name
				table.insert(undo, function() inst.Name = old end)
			elseif kind == "reparent" then
				local inst = registry[op.node_id]
				local old = inst.Parent
				inst.Parent = if op.parent_id then registry[op.parent_id] else self:home(inst.ClassName)
				table.insert(undo, function() inst.Parent = old end)
			elseif kind == "delete" then
				-- Parent = nil (not Destroy) so compensation and Studio undo
				-- can bring it back.
				local inst = registry[op.node_id]
				local old = inst.Parent
				inst.Parent = nil
				registry[op.node_id] = nil
				table.insert(undo, function()
					inst.Parent = old
					registry[op.node_id] = inst
				end)
			end
		end)
		if not ok then
			for j = #undo, 1, -1 do
				pcall(undo[j])
			end
			return false, { { index = i - 1, message = tostring(err) } }
		end
	end

	-- Record the confirmed revision on managed roots (inside the same
	-- ChangeHistory recording, so a Studio undo also reverts it).
	for _, inst in registry do
		if inst.Parent == self:home(inst.ClassName) then
			inst:SetAttribute(ATTR_REVISION, batch.target_revision)
		end
	end
	return true, {}
end

-- Meshes by the name Creativity gave them, inside these instances:
-- { { name = "cr_…", mesh_id = "rbxassetid://…" } }.
function Protocol.collectMeshes(list: { any }): { any }
	local out, seen = {}, {}
	local function look(inst)
		if inst.ClassName == "MeshPart" then
			local name = string.match(inst.Name, "cr_%x%x%x%x%x%x%x%x%x%x%x%x%x%x%x%x")
			local id = string.match(tostring(inst.MeshId), "%d+$")
			if name and id and not seen[name] then
				seen[name] = true
				table.insert(out, { name = name, mesh_id = "rbxassetid://" .. id })
			end
		end
	end
	for _, inst in list do
		look(inst)
		for _, d in inst:GetDescendants() do look(d) end
	end
	return out
end

local B64 = {}
do
	local alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
	for i = 1, #alphabet do
		B64[string.byte(alphabet, i)] = i - 1
	end
end

--- Bytes of a base64 string (images Creativity sends as RGBA).
function Protocol.decodeBase64(s: string): buffer
	local n = #s
	local pad = 0
	if string.sub(s, -2) == "==" then pad = 2 elseif string.sub(s, -1) == "=" then pad = 1 end
	local out = buffer.create(n // 4 * 3 - pad)
	local o = 0
	local size = buffer.len(out)
	for i = 1, n, 4 do
		local a, b, c, d = string.byte(s, i, i + 3)
		local v = bit32.lshift(B64[a] or 0, 18) + bit32.lshift(B64[b] or 0, 12) + bit32.lshift(B64[c] or 0, 6) + (B64[d] or 0)
		if o < size then buffer.writeu8(out, o, bit32.extract(v, 16, 8)) end
		if o + 1 < size then buffer.writeu8(out, o + 1, bit32.extract(v, 8, 8)) end
		if o + 2 < size then buffer.writeu8(out, o + 2, bit32.extract(v, 0, 8)) end
		o += 3
	end
	return out
end

return Protocol
