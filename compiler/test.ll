; ModuleID = 'test'
source_filename = "test"

%Color = type { i8, i8, i8, i8 }
%Ball = type { i32, i32, i32, i32 }
%Paddle = type { i32, i32 }
%Game = type { %Paddle, %Paddle, %Ball }

@value = constant %Color { i8 -1, i8 -1, i8 -1, i8 -1 }
@value.1 = constant %Color { i8 0, i8 0, i8 0, i8 -1 }
@string = constant [5 x i8] c"pong\00"

define i32 @color_to_u32(%Color %0) {
entry:
  %"param_SymbolId(43)" = alloca %Color, align 8
  store %Color %0, ptr %"param_SymbolId(43)", align 1
  %r = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(43)", i32 0, i32 0
  %load_ptr = load i8, ptr %r, align 1
  %int_to_int = zext i8 %load_ptr to i32
  %g = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(43)", i32 0, i32 1
  %load_ptr1 = load i8, ptr %g, align 1
  %int_to_int2 = zext i8 %load_ptr1 to i32
  %shl = shl i32 %int_to_int2, 8
  %"bitwise or" = or i32 %int_to_int, %shl
  %b = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(43)", i32 0, i32 2
  %load_ptr3 = load i8, ptr %b, align 1
  %int_to_int4 = zext i8 %load_ptr3 to i32
  %shl5 = shl i32 %int_to_int4, 16
  %"bitwise or6" = or i32 %"bitwise or", %shl5
  %a = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(43)", i32 0, i32 3
  %load_ptr7 = load i8, ptr %a, align 1
  %int_to_int8 = zext i8 %load_ptr7 to i32
  %shl9 = shl i32 %int_to_int8, 24
  %"bitwise or10" = or i32 %"bitwise or6", %shl9
  ret i32 %"bitwise or10"
}

define %Ball @new_ball() {
entry:
  ret %Ball { i32 400, i32 225, i32 4, i32 3 }
}

define void @move_paddle(ptr %0, i1 %1, i1 %2) {
entry:
  %"param_SymbolId(46)" = alloca i1, align 1
  %"param_SymbolId(45)" = alloca i1, align 1
  %"param_SymbolId(44)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(44)", align 8
  store i1 %1, ptr %"param_SymbolId(45)", align 1
  store i1 %2, ptr %"param_SymbolId(46)", align 1
  %load_ptr = load i1, ptr %"param_SymbolId(45)", align 1
  %load_ptr1 = load ptr, ptr %"param_SymbolId(44)", align 8
  %y = getelementptr inbounds nuw %Paddle, ptr %load_ptr1, i32 0, i32 1
  %load_ptr2 = load i32, ptr %y, align 4
  %sgt = icmp sgt i32 %load_ptr2, 0
  %and = and i1 %load_ptr, %sgt
  br i1 %and, label %then_block, label %else_block

then_block:                                       ; preds = %entry
  %load_ptr3 = load ptr, ptr %"param_SymbolId(44)", align 8
  %y4 = getelementptr inbounds nuw %Paddle, ptr %load_ptr3, i32 0, i32 1
  %old_value = load i32, ptr %y4, align 4
  %sub = sub i32 %old_value, 5
  store i32 %sub, ptr %y4, align 4
  br label %continue_block

else_block:                                       ; preds = %entry
  br label %continue_block

continue_block:                                   ; preds = %else_block, %then_block
  %load_ptr8 = load i1, ptr %"param_SymbolId(46)", align 1
  %load_ptr9 = load ptr, ptr %"param_SymbolId(44)", align 8
  %y10 = getelementptr inbounds nuw %Paddle, ptr %load_ptr9, i32 0, i32 1
  %load_ptr11 = load i32, ptr %y10, align 4
  %slt = icmp slt i32 %load_ptr11, 370
  %and12 = and i1 %load_ptr8, %slt
  br i1 %and12, label %then_block5, label %else_block6

then_block5:                                      ; preds = %continue_block
  %load_ptr13 = load ptr, ptr %"param_SymbolId(44)", align 8
  %y14 = getelementptr inbounds nuw %Paddle, ptr %load_ptr13, i32 0, i32 1
  %old_value15 = load i32, ptr %y14, align 4
  %add = add i32 %old_value15, 5
  store i32 %add, ptr %y14, align 4
  br label %continue_block7

else_block6:                                      ; preds = %continue_block
  br label %continue_block7

continue_block7:                                  ; preds = %else_block6, %then_block5
  ret void
}

define i1 @hits(ptr %0, ptr %1) {
entry:
  %"param_SymbolId(48)" = alloca ptr, align 8
  %"param_SymbolId(47)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(47)", align 8
  store ptr %1, ptr %"param_SymbolId(48)", align 8
  %load_ptr = load ptr, ptr %"param_SymbolId(48)", align 8
  %y = getelementptr inbounds nuw %Ball, ptr %load_ptr, i32 0, i32 1
  %load_ptr1 = load i32, ptr %y, align 4
  %load_ptr2 = load ptr, ptr %"param_SymbolId(47)", align 8
  %y3 = getelementptr inbounds nuw %Paddle, ptr %load_ptr2, i32 0, i32 1
  %load_ptr4 = load i32, ptr %y3, align 4
  %sgt = icmp sgt i32 %load_ptr1, %load_ptr4
  %load_ptr5 = load ptr, ptr %"param_SymbolId(48)", align 8
  %y6 = getelementptr inbounds nuw %Ball, ptr %load_ptr5, i32 0, i32 1
  %load_ptr7 = load i32, ptr %y6, align 4
  %load_ptr8 = load ptr, ptr %"param_SymbolId(47)", align 8
  %y9 = getelementptr inbounds nuw %Paddle, ptr %load_ptr8, i32 0, i32 1
  %load_ptr10 = load i32, ptr %y9, align 4
  %add = add i32 %load_ptr10, 80
  %slt = icmp slt i32 %load_ptr7, %add
  %and = and i1 %sgt, %slt
  ret i1 %and
}

define void @update_ball(ptr %0) {
entry:
  %"var_SymbolId(50)" = alloca ptr, align 8
  %"param_SymbolId(49)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(49)", align 8
  %load_ptr = load ptr, ptr %"param_SymbolId(49)", align 8
  %ball = getelementptr inbounds nuw %Game, ptr %load_ptr, i32 0, i32 2
  store ptr %ball, ptr %"var_SymbolId(50)", align 8
  %load_ptr1 = load ptr, ptr %"var_SymbolId(50)", align 8
  %x = getelementptr inbounds nuw %Ball, ptr %load_ptr1, i32 0, i32 0
  %old_value = load i32, ptr %x, align 4
  %load_ptr2 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vx = getelementptr inbounds nuw %Ball, ptr %load_ptr2, i32 0, i32 2
  %load_ptr3 = load i32, ptr %vx, align 4
  %add = add i32 %old_value, %load_ptr3
  store i32 %add, ptr %x, align 4
  %load_ptr4 = load ptr, ptr %"var_SymbolId(50)", align 8
  %y = getelementptr inbounds nuw %Ball, ptr %load_ptr4, i32 0, i32 1
  %old_value5 = load i32, ptr %y, align 4
  %load_ptr6 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vy = getelementptr inbounds nuw %Ball, ptr %load_ptr6, i32 0, i32 3
  %load_ptr7 = load i32, ptr %vy, align 4
  %add8 = add i32 %old_value5, %load_ptr7
  store i32 %add8, ptr %y, align 4
  %load_ptr9 = load ptr, ptr %"var_SymbolId(50)", align 8
  %y10 = getelementptr inbounds nuw %Ball, ptr %load_ptr9, i32 0, i32 1
  %load_ptr11 = load i32, ptr %y10, align 4
  %slt = icmp slt i32 %load_ptr11, 0
  %load_ptr12 = load ptr, ptr %"var_SymbolId(50)", align 8
  %y13 = getelementptr inbounds nuw %Ball, ptr %load_ptr12, i32 0, i32 1
  %load_ptr14 = load i32, ptr %y13, align 4
  %sgt = icmp sgt i32 %load_ptr14, 450
  %or = or i1 %slt, %sgt
  br i1 %or, label %then_block, label %else_block

then_block:                                       ; preds = %entry
  %load_ptr15 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vy16 = getelementptr inbounds nuw %Ball, ptr %load_ptr15, i32 0, i32 3
  %old_value17 = load i32, ptr %vy16, align 4
  %load_ptr18 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vy19 = getelementptr inbounds nuw %Ball, ptr %load_ptr18, i32 0, i32 3
  %load_ptr20 = load i32, ptr %vy19, align 4
  %neg = sub i32 0, %load_ptr20
  store i32 %neg, ptr %vy16, align 4
  br label %continue_block

else_block:                                       ; preds = %entry
  br label %continue_block

continue_block:                                   ; preds = %else_block, %then_block
  %load_ptr24 = load ptr, ptr %"var_SymbolId(50)", align 8
  %x25 = getelementptr inbounds nuw %Ball, ptr %load_ptr24, i32 0, i32 0
  %load_ptr26 = load i32, ptr %x25, align 4
  %slt27 = icmp slt i32 %load_ptr26, 30
  %load_ptr28 = load ptr, ptr %"param_SymbolId(49)", align 8
  %left = getelementptr inbounds nuw %Game, ptr %load_ptr28, i32 0, i32 0
  %load_ptr29 = load ptr, ptr %"var_SymbolId(50)", align 8
  %indirect_call = call i1 @hits(ptr %left, ptr %load_ptr29)
  %and = and i1 %slt27, %indirect_call
  br i1 %and, label %then_block21, label %else_block22

then_block21:                                     ; preds = %continue_block
  %load_ptr30 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vx31 = getelementptr inbounds nuw %Ball, ptr %load_ptr30, i32 0, i32 2
  %old_value32 = load i32, ptr %vx31, align 4
  store i32 4, ptr %vx31, align 4
  br label %continue_block23

else_block22:                                     ; preds = %continue_block
  br label %continue_block23

continue_block23:                                 ; preds = %else_block22, %then_block21
  %load_ptr36 = load ptr, ptr %"var_SymbolId(50)", align 8
  %x37 = getelementptr inbounds nuw %Ball, ptr %load_ptr36, i32 0, i32 0
  %load_ptr38 = load i32, ptr %x37, align 4
  %sgt39 = icmp sgt i32 %load_ptr38, 770
  %load_ptr40 = load ptr, ptr %"param_SymbolId(49)", align 8
  %right = getelementptr inbounds nuw %Game, ptr %load_ptr40, i32 0, i32 1
  %load_ptr41 = load ptr, ptr %"var_SymbolId(50)", align 8
  %indirect_call42 = call i1 @hits(ptr %right, ptr %load_ptr41)
  %and43 = and i1 %sgt39, %indirect_call42
  br i1 %and43, label %then_block33, label %else_block34

then_block33:                                     ; preds = %continue_block23
  %load_ptr44 = load ptr, ptr %"var_SymbolId(50)", align 8
  %vx45 = getelementptr inbounds nuw %Ball, ptr %load_ptr44, i32 0, i32 2
  %old_value46 = load i32, ptr %vx45, align 4
  store i32 -4, ptr %vx45, align 4
  br label %continue_block35

else_block34:                                     ; preds = %continue_block23
  br label %continue_block35

continue_block35:                                 ; preds = %else_block34, %then_block33
  %load_ptr50 = load ptr, ptr %"var_SymbolId(50)", align 8
  %x51 = getelementptr inbounds nuw %Ball, ptr %load_ptr50, i32 0, i32 0
  %load_ptr52 = load i32, ptr %x51, align 4
  %slt53 = icmp slt i32 %load_ptr52, 0
  %load_ptr54 = load ptr, ptr %"var_SymbolId(50)", align 8
  %x55 = getelementptr inbounds nuw %Ball, ptr %load_ptr54, i32 0, i32 0
  %load_ptr56 = load i32, ptr %x55, align 4
  %sgt57 = icmp sgt i32 %load_ptr56, 800
  %or58 = or i1 %slt53, %sgt57
  br i1 %or58, label %then_block47, label %else_block48

then_block47:                                     ; preds = %continue_block35
  %load_ptr59 = load ptr, ptr %"var_SymbolId(50)", align 8
  %old_value60 = load %Ball, ptr %load_ptr59, align 4
  %indirect_call61 = call %Ball @new_ball()
  store %Ball %indirect_call61, ptr %load_ptr59, align 4
  br label %continue_block49

else_block48:                                     ; preds = %continue_block35
  br label %continue_block49

continue_block49:                                 ; preds = %else_block48, %then_block47
  ret void
}

define void @update(ptr %0) {
entry:
  %"param_SymbolId(51)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(51)", align 8
  %load_ptr = load ptr, ptr %"param_SymbolId(51)", align 8
  %left = getelementptr inbounds nuw %Game, ptr %load_ptr, i32 0, i32 0
  %indirect_call = call i1 @IsKeyDown(i32 87)
  %indirect_call1 = call i1 @IsKeyDown(i32 83)
  call void @move_paddle(ptr %left, i1 %indirect_call, i1 %indirect_call1)
  %load_ptr2 = load ptr, ptr %"param_SymbolId(51)", align 8
  %right = getelementptr inbounds nuw %Game, ptr %load_ptr2, i32 0, i32 1
  %indirect_call3 = call i1 @IsKeyDown(i32 265)
  %indirect_call4 = call i1 @IsKeyDown(i32 264)
  call void @move_paddle(ptr %right, i1 %indirect_call3, i1 %indirect_call4)
  %load_ptr5 = load ptr, ptr %"param_SymbolId(51)", align 8
  call void @update_ball(ptr %load_ptr5)
  ret void
}

define void @draw_paddle(ptr %0) {
entry:
  %"param_SymbolId(52)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(52)", align 8
  %load_ptr = load ptr, ptr %"param_SymbolId(52)", align 8
  %x = getelementptr inbounds nuw %Paddle, ptr %load_ptr, i32 0, i32 0
  %load_ptr1 = load i32, ptr %x, align 4
  %load_ptr2 = load ptr, ptr %"param_SymbolId(52)", align 8
  %y = getelementptr inbounds nuw %Paddle, ptr %load_ptr2, i32 0, i32 1
  %load_ptr3 = load i32, ptr %y, align 4
  %load_ptr4 = load %Color, ptr @value, align 1
  call void @draw_rectangle(i32 %load_ptr1, i32 %load_ptr3, i32 10, i32 80, %Color %load_ptr4)
  ret void
}

define void @draw(ptr %0) {
entry:
  %"param_SymbolId(53)" = alloca ptr, align 8
  store ptr %0, ptr %"param_SymbolId(53)", align 8
  call void @BeginDrawing()
  %load_ptr = load %Color, ptr @value.1, align 1
  call void @clear_background(%Color %load_ptr)
  %load_ptr1 = load ptr, ptr %"param_SymbolId(53)", align 8
  %left = getelementptr inbounds nuw %Game, ptr %load_ptr1, i32 0, i32 0
  call void @draw_paddle(ptr %left)
  %load_ptr2 = load ptr, ptr %"param_SymbolId(53)", align 8
  %right = getelementptr inbounds nuw %Game, ptr %load_ptr2, i32 0, i32 1
  call void @draw_paddle(ptr %right)
  %load_ptr3 = load ptr, ptr %"param_SymbolId(53)", align 8
  %ball = getelementptr inbounds nuw %Game, ptr %load_ptr3, i32 0, i32 2
  %x = getelementptr inbounds nuw %Ball, ptr %ball, i32 0, i32 0
  %load_ptr4 = load i32, ptr %x, align 4
  %sub = sub i32 %load_ptr4, 5
  %load_ptr5 = load ptr, ptr %"param_SymbolId(53)", align 8
  %ball6 = getelementptr inbounds nuw %Game, ptr %load_ptr5, i32 0, i32 2
  %y = getelementptr inbounds nuw %Ball, ptr %ball6, i32 0, i32 1
  %load_ptr7 = load i32, ptr %y, align 4
  %sub8 = sub i32 %load_ptr7, 5
  %load_ptr9 = load %Color, ptr @value, align 1
  call void @draw_rectangle(i32 %sub, i32 %sub8, i32 10, i32 10, %Color %load_ptr9)
  call void @EndDrawing()
  ret void
}

define void @main() {
entry:
  %"var_SymbolId(54)" = alloca %Game, align 8
  %tmp_place_alloca = alloca { i64, ptr }, align 8
  store { i64, ptr } { i64 4, ptr @string }, ptr %tmp_place_alloca, align 8
  %slice_data = getelementptr inbounds nuw { i64, ptr }, ptr %tmp_place_alloca, i32 0, i32 1
  %load_ptr = load ptr, ptr %slice_data, align 8
  call void @InitWindow(i32 800, i32 450, ptr %load_ptr)
  call void @SetTargetFPS(i32 60)
  %indirect_call = call %Ball @new_ball()
  %tuple = insertvalue %Game { %Paddle { i32 20, i32 185 }, %Paddle { i32 770, i32 185 }, %Ball undef }, %Ball %indirect_call, 2
  store %Game %tuple, ptr %"var_SymbolId(54)", align 4
  %indirect_call1 = call i1 @WindowShouldClose()
  %neg = xor i1 %indirect_call1, true
  br i1 %neg, label %loop_block, label %merge_block

loop_block:                                       ; preds = %step_block, %entry
  call void @update(ptr %"var_SymbolId(54)")
  call void @draw(ptr %"var_SymbolId(54)")
  br label %step_block

step_block:                                       ; preds = %loop_block
  %indirect_call2 = call i1 @WindowShouldClose()
  %neg3 = xor i1 %indirect_call2, true
  br i1 %neg3, label %loop_block, label %merge_block

merge_block:                                      ; preds = %step_block, %entry
  call void @CloseWindow()
  ret void
}

declare void @InitWindow(i32, i32, ptr)

declare i1 @WindowShouldClose()

declare void @CloseWindow()

declare void @DrawRectangle(i32, i32, i32, i32, i32)

declare void @DrawRectangleLines(i32, i32, i32, i32, i32)

declare void @DrawCircle(i32, i32, float, i32)

declare void @ClearBackground(i32)

declare void @BeginDrawing()

declare void @EndDrawing()

declare i1 @IsKeyDown(i32)

declare void @SetTargetFPS(i32)

define i32 @_color_to_u32(%Color %0) {
entry:
  %"param_SymbolId(75)" = alloca %Color, align 8
  store %Color %0, ptr %"param_SymbolId(75)", align 1
  %r = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(75)", i32 0, i32 0
  %load_ptr = load i8, ptr %r, align 1
  %int_to_int = zext i8 %load_ptr to i32
  %g = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(75)", i32 0, i32 1
  %load_ptr1 = load i8, ptr %g, align 1
  %int_to_int2 = zext i8 %load_ptr1 to i32
  %shl = shl i32 %int_to_int2, 8
  %"bitwise or" = or i32 %int_to_int, %shl
  %b = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(75)", i32 0, i32 2
  %load_ptr3 = load i8, ptr %b, align 1
  %int_to_int4 = zext i8 %load_ptr3 to i32
  %shl5 = shl i32 %int_to_int4, 16
  %"bitwise or6" = or i32 %"bitwise or", %shl5
  %a = getelementptr inbounds nuw %Color, ptr %"param_SymbolId(75)", i32 0, i32 3
  %load_ptr7 = load i8, ptr %a, align 1
  %int_to_int8 = zext i8 %load_ptr7 to i32
  %shl9 = shl i32 %int_to_int8, 24
  %"bitwise or10" = or i32 %"bitwise or6", %shl9
  ret i32 %"bitwise or10"
}

define void @draw_rectangle(i32 %0, i32 %1, i32 %2, i32 %3, %Color %4) {
entry:
  %"param_SymbolId(80)" = alloca %Color, align 8
  %"param_SymbolId(79)" = alloca i32, align 4
  %"param_SymbolId(78)" = alloca i32, align 4
  %"param_SymbolId(77)" = alloca i32, align 4
  %"param_SymbolId(76)" = alloca i32, align 4
  store i32 %0, ptr %"param_SymbolId(76)", align 4
  store i32 %1, ptr %"param_SymbolId(77)", align 4
  store i32 %2, ptr %"param_SymbolId(78)", align 4
  store i32 %3, ptr %"param_SymbolId(79)", align 4
  store %Color %4, ptr %"param_SymbolId(80)", align 1
  %load_ptr = load i32, ptr %"param_SymbolId(76)", align 4
  %load_ptr1 = load i32, ptr %"param_SymbolId(77)", align 4
  %load_ptr2 = load i32, ptr %"param_SymbolId(78)", align 4
  %load_ptr3 = load i32, ptr %"param_SymbolId(79)", align 4
  %load_ptr4 = load %Color, ptr %"param_SymbolId(80)", align 1
  %indirect_call = call i32 @_color_to_u32(%Color %load_ptr4)
  call void @DrawRectangle(i32 %load_ptr, i32 %load_ptr1, i32 %load_ptr2, i32 %load_ptr3, i32 %indirect_call)
  ret void
}

define void @draw_rectangle_lines(i32 %0, i32 %1, i32 %2, i32 %3, %Color %4) {
entry:
  %"param_SymbolId(85)" = alloca %Color, align 8
  %"param_SymbolId(84)" = alloca i32, align 4
  %"param_SymbolId(83)" = alloca i32, align 4
  %"param_SymbolId(82)" = alloca i32, align 4
  %"param_SymbolId(81)" = alloca i32, align 4
  store i32 %0, ptr %"param_SymbolId(81)", align 4
  store i32 %1, ptr %"param_SymbolId(82)", align 4
  store i32 %2, ptr %"param_SymbolId(83)", align 4
  store i32 %3, ptr %"param_SymbolId(84)", align 4
  store %Color %4, ptr %"param_SymbolId(85)", align 1
  %load_ptr = load i32, ptr %"param_SymbolId(81)", align 4
  %load_ptr1 = load i32, ptr %"param_SymbolId(82)", align 4
  %load_ptr2 = load i32, ptr %"param_SymbolId(83)", align 4
  %load_ptr3 = load i32, ptr %"param_SymbolId(84)", align 4
  %load_ptr4 = load %Color, ptr %"param_SymbolId(85)", align 1
  %indirect_call = call i32 @_color_to_u32(%Color %load_ptr4)
  call void @DrawRectangleLines(i32 %load_ptr, i32 %load_ptr1, i32 %load_ptr2, i32 %load_ptr3, i32 %indirect_call)
  ret void
}

define void @draw_circle(i32 %0, i32 %1, float %2, %Color %3) {
entry:
  %"param_SymbolId(89)" = alloca %Color, align 8
  %"param_SymbolId(88)" = alloca float, align 4
  %"param_SymbolId(87)" = alloca i32, align 4
  %"param_SymbolId(86)" = alloca i32, align 4
  store i32 %0, ptr %"param_SymbolId(86)", align 4
  store i32 %1, ptr %"param_SymbolId(87)", align 4
  store float %2, ptr %"param_SymbolId(88)", align 4
  store %Color %3, ptr %"param_SymbolId(89)", align 1
  %load_ptr = load i32, ptr %"param_SymbolId(86)", align 4
  %load_ptr1 = load i32, ptr %"param_SymbolId(87)", align 4
  %load_ptr2 = load float, ptr %"param_SymbolId(88)", align 4
  %load_ptr3 = load %Color, ptr %"param_SymbolId(89)", align 1
  %indirect_call = call i32 @_color_to_u32(%Color %load_ptr3)
  call void @DrawCircle(i32 %load_ptr, i32 %load_ptr1, float %load_ptr2, i32 %indirect_call)
  ret void
}

define void @clear_background(%Color %0) {
entry:
  %"param_SymbolId(90)" = alloca %Color, align 8
  store %Color %0, ptr %"param_SymbolId(90)", align 1
  %load_ptr = load %Color, ptr %"param_SymbolId(90)", align 1
  %indirect_call = call i32 @_color_to_u32(%Color %load_ptr)
  call void @ClearBackground(i32 %indirect_call)
  ret void
}
