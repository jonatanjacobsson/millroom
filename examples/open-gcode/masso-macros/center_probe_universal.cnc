; UNIVERSAL CENTER PROBE MACRO
; This macro automatically probes X, Y, or both axes based on which dimensions you provide
;
; REQUIREMENTS:
; - Machine should be pre-positioned near the center of the workpiece
; - Touch probe must be installed and configured
; - Set workpiece dimensions for the axes you want to probe
;
; AUTO-DETECTION:
; - Set #1 (width) only → probes X-axis only
; - Set #2 (depth) only → probes Y-axis only  
; - Set both #1 and #2 → probes both X and Y axes
;
; USAGE:
; 1. Position machine near center of workpiece
; 2. Set #1 = [workpiece width] (to enable X-axis probing)
; 3. Set #2 = [workpiece depth] (to enable Y-axis probing)
; 4. (Optional) Set #3 = [safe Z height] (default: 5mm above zero)
; 5. (Optional) Set #4 = [probing Z height] (default: 5mm below zero)
; 6. (Optional) Set #5 = [probe feed rate] (default: 100mm/min)
; 7. (Optional) Set #6 = [retract distance] (default: 2mm)
; 8. (Optional) Set #7 = [safety margin] (default: 10mm extra travel distance)
; 9. (Optional) Set #18 = [Z descent feed rate] (default: 300mm/min)
; 10. Run this macro
;
; VARIABLES USED:
; #1 = Workpiece width for X probing (INPUT - set to enable X probing)
; #2 = Workpiece depth for Y probing (INPUT - set to enable Y probing)
; #3 = Safe Z height (default 5mm above zero)
; #4 = Probing Z height (default 5mm below zero)
; #5 = Probe feed rate (default 100mm/min)
; #6 = Retract distance (default 2mm)
; #7 = Safety margin distance (default 5mm extra travel)
; #8 = Current X position (saved)
; #9 = Current Y position (saved)
; #10 = Half width for X moves
; #11 = Half depth for Y moves
; #12 = Left probe position (X)
; #13 = Right probe position (X)
; #14 = Front probe position (Y)
; #15 = Back probe position (Y)
; #16 = Calculated X center
; #17 = Calculated Y center
; #18 = Z descent feed rate (default 300mm/min)

; ===== USER PARAMETERS (edit these values as needed) =====
; Uncomment and set these values, or set via MDI before running macro

; #1 = 50     ; Workpiece width (uncomment to enable X probing)
; #2 = 30     ; Workpiece depth (uncomment to enable Y probing)  
; #3 = 5      ; Safe Z height (uncomment to override default)
; #4 = -5     ; Probing Z height (uncomment to override default)
; #5 = 100    ; Probe feed rate (uncomment to override default)
; #6 = 2      ; Retract distance (uncomment to override default)
; #7 = 10     ; Safety margin distance (uncomment to override default)
; #18 = 300   ; Z descent feed rate (uncomment to override default)

; ===== INPUT VALIDATION =====

; Check that at least one dimension is provided
IF [#1 EQ 0 AND #2 EQ 0] THEN
    (MSG, ERROR: Set #1 (width) and/or #2 (depth) to enable probing)
    M30
ENDIF

; ===== PARAMETER SETUP =====

; Save current positions
#8 = #5021  ; Current X position
#9 = #5022  ; Current Y position

; Set default parameters if not specified
IF [#3 EQ 0] THEN
    #3 = 5      ; Default safe Z height
ENDIF
IF [#4 EQ 0] THEN
    #4 = -5     ; Default probing Z height
ENDIF
IF [#5 EQ 0] THEN
    #5 = 100    ; Default probe feed rate
ENDIF
IF [#6 EQ 0] THEN
    #6 = 2      ; Default retract distance
ENDIF
IF [#7 EQ 0] THEN
    #7 = 10     ; Default safety margin distance
ENDIF
IF [#18 EQ 0] THEN
    #18 = 300   ; Default Z descent feed rate
ENDIF

; Calculate half dimensions with safety margins
IF [#1 GT 0] THEN
    #10 = [#1 / 2 + #7]  ; Half width plus safety margin
ENDIF
IF [#2 GT 0] THEN
    #11 = [#2 / 2 + #7]  ; Half depth plus safety margin
ENDIF

; Display start message based on what will be probed
(MSG, Starting center probe cycle)
IF [#1 GT 0] THEN
    (MSG, X-axis: Width #1)
ENDIF
IF [#2 GT 0] THEN
    (MSG, Y-axis: Depth #2)
ENDIF

; Move to safe Z height
G0 Z#3

; ===== X-AXIS PROBING =====

IF [#1 GT 0] THEN
    ; PROBE LEFT SIDE
    G0 X[#8 - #10] Y#9    ; Move to left start position
    G38.2 Z#4 F#18        ; Probe down to probing height (stops if contact)
    G38.2 X[#8 + #10] F#5 ; Probe toward center
    #12 = #5061           ; Store left probe position
    G0 X[#12 - #6]        ; Retract from probe
    G0 Z#3                ; Return to safe height
    
    ; PROBE RIGHT SIDE
    G0 X[#8 + #10]        ; Move to right start position
    G38.2 Z#4 F#18        ; Probe down to probing height (stops if contact)
    G38.2 X[#8 - #10] F#5 ; Probe toward center
    #13 = #5061           ; Store right probe position
    G0 X[#13 + #6]        ; Retract from probe
    G0 Z#3                ; Return to safe height
    
    ; Calculate X center
    #16 = [[#12 + #13] / 2]
    
    ; Move to X center
    G0 X#16
ENDIF

; ===== Y-AXIS PROBING =====

IF [#2 GT 0] THEN
    ; Position for Y probing
    IF [#1 EQ 0] THEN
        G0 X#8            ; Stay at original X if Y-only mode
    ENDIF
    ; (If both axes, already at calculated X center)
    
    ; PROBE FRONT SIDE
    G0 Y[#9 - #11]        ; Move to front start position
    G38.2 Z#4 F#18        ; Probe down to probing height (stops if contact)
    G38.2 Y[#9 + #11] F#5 ; Probe toward center
    #14 = #5062           ; Store front probe position
    G0 Y[#14 - #6]        ; Retract from probe
    G0 Z#3                ; Return to safe height
    
    ; PROBE BACK SIDE
    G0 Y[#9 + #11]        ; Move to back start position
    G38.2 Z#4 F#18        ; Probe down to probing height (stops if contact)
    G38.2 Y[#9 - #11] F#5 ; Probe toward center
    #15 = #5062           ; Store back probe position
    G0 Y[#15 + #6]        ; Retract from probe
    G0 Z#3                ; Return to safe height
    
    ; Calculate Y center
    #17 = [[#14 + #15] / 2]
    
    ; Move to Y center
    G0 Y#17
ENDIF

; ===== SET WORK COORDINATES =====

; Move to safe Z height
G0 Z#3

; Set work coordinate zeros based on what was probed
IF [#1 GT 0] THEN
    G10 L20 P1 X0         ; Set X zero if X was probed
ENDIF
IF [#2 GT 0] THEN
    G10 L20 P1 Y0         ; Set Y zero if Y was probed
ENDIF

; ===== DISPLAY RESULTS =====

IF [#1 GT 0] THEN
    (MSG, X-axis probing complete!)
    (MSG, Left: #12, Right: #13, Center: #16)
    (MSG, Work coordinate X0 set at center)
ENDIF

IF [#2 GT 0] THEN
    (MSG, Y-axis probing complete!)
    (MSG, Front: #14, Back: #15, Center: #17)
    (MSG, Work coordinate Y0 set at center)
ENDIF

; End program
M30
