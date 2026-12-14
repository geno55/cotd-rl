-- Harness speed probe: wait N frames with no callbacks.
function main()
  D.wait(tonumber(N or "20000"))
end
